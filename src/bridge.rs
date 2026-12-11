//! The executor bridge (design section b): one job per
//! `UnrealEditor-Cmd` subprocess, artefacts exchanged through a
//! host-owned job directory. No daemon, no socket, no linked library.
//!
//! Failure classes are never merged: `INFRA` (binary missing / pin
//! mismatch / spawn / daemon leak), `PROGRAMME` (the driver or a UE
//! operation failed inside the editor), `REFUSAL` (a named validation
//! refusal, returned before spawn where Rust can detect it),
//! `OVER-CAP` (a host cap fired). Caller-facing errors are slimmed;
//! the raw editor log tail lives in the job record only.
//!
//! Lifetime: the editor runs as a process-group child of the host.
//! On timeout the whole group is killed and reaped. Partial outputs
//! are quarantined by move, never admitted. Every output is labelled
//! `determinism: frozen-not-reproducible` (design section c).

use std::fmt;
use std::fs;
use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::glb::{glb_triangle_count, sha256_bytes, sha256_file};
use crate::settings::{Operation, Settings, validate_settings};

/// Default wall-clock cap per job, in seconds (design section b:
/// GeoFunc-parity proposal, to be fixed by P2-L3 measurement).
pub const DEFAULT_TIMEOUT_S: u64 = 900;
/// Default memory budget for the editor process group, in GiB.
/// Carried in the config contract (the doctor and the job record
/// name it); host-level enforcement is a P2-L3 measurement question,
/// so this crate does not claim an enforcement it does not perform.
pub const DEFAULT_MEM_GB: u64 = 16;
/// Output byte cap per job (all outputs summed).
pub const DEFAULT_OUTPUT_BYTES_MAX: u64 = 512 * 1024 * 1024;
/// Output triangle cap per job (all outputs summed, from GLB
/// accessor counts).
pub const DEFAULT_TRIANGLES_MAX: u64 = 10_000_000;
/// Input byte cap per artefact.
pub const INPUT_BYTES_MAX: u64 = 256 * 1024 * 1024;
/// Inputs per job cap.
pub const INPUTS_MAX: usize = 64;
/// How much of the editor log tail is retained in the job record.
pub const LOG_TAIL_BYTES_MAX: usize = 64 * 1024;

/// The Python driver template, emitted per job as data. The driver is
/// an artefact of this crate, not hand-maintained per engine.
pub const DRIVER_TEMPLATE: &str = include_str!("../templates/driver.py");
/// The throwaway project template, emitted per job as data.
pub const PROJECT_TEMPLATE: &str = include_str!("../templates/uehost_job.uproject");

/// A named validation refusal. Returned before spawn wherever Rust
/// can detect the problem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal(pub String);

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "REFUSAL({})", self.0)
    }
}

impl std::error::Error for Refusal {}

/// A run's failure class (design section b). `Ok` carries the record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunClass {
    Ok,
    Infra(String),
    Programme(String),
    Refusal(String),
    OverCap(String),
}

impl RunClass {
    /// The class name as it appears in `uehost-result/1`.
    pub fn name(&self) -> &'static str {
        match self {
            RunClass::Ok => "OK",
            RunClass::Infra(_) => "INFRA",
            RunClass::Programme(_) => "PROGRAMME",
            RunClass::Refusal(_) => "REFUSAL",
            RunClass::OverCap(_) => "OVER-CAP",
        }
    }

    /// The slimmed detail, if any.
    pub fn detail(&self) -> Option<&str> {
        match self {
            RunClass::Ok => None,
            RunClass::Infra(d)
            | RunClass::Programme(d)
            | RunClass::Refusal(d)
            | RunClass::OverCap(d) => Some(d),
        }
    }
}

impl fmt::Display for RunClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.detail() {
            None => write!(f, "OK"),
            Some(d) => write!(f, "{}({d})", self.name()),
        }
    }
}

impl From<Refusal> for RunClass {
    fn from(refusal: Refusal) -> Self {
        RunClass::Refusal(refusal.0)
    }
}

/// Where the bridge finds its hosted editor. Paths are explicit: the
/// bridge never guesses a binary (GeoFunc rule).
#[derive(Debug, Clone)]
pub struct BridgeConfig {
    /// The pinned `UnrealEditor-Cmd` binary (UEHOST_EDITOR_CMD).
    pub editor_cmd: PathBuf,
    /// Job directories live under `<work_root>/jobs/`.
    pub work_root: PathBuf,
    /// The engine install root the editor belongs to (for the pin
    /// check against `Engine/Build/Build.version`).
    pub engine_root: PathBuf,
    pub timeout_s: u64,
    pub mem_gb: u64,
    pub output_bytes_max: u64,
    pub triangles_max: u64,
}

impl BridgeConfig {
    /// Build a config from explicit paths, with the caps of record.
    pub fn new(editor_cmd: PathBuf, work_root: PathBuf, engine_root: PathBuf) -> BridgeConfig {
        BridgeConfig {
            editor_cmd,
            work_root,
            engine_root,
            timeout_s: DEFAULT_TIMEOUT_S,
            mem_gb: DEFAULT_MEM_GB,
            output_bytes_max: DEFAULT_OUTPUT_BYTES_MAX,
            triangles_max: DEFAULT_TRIANGLES_MAX,
        }
    }

    /// Build a config from the environment contract of
    /// `config/uehost.env.example`: `UEHOST_EDITOR_CMD` and
    /// `UEHOST_WORK_ROOT` are required; the caps are optional
    /// overrides. A missing variable is an INFRA refusal of the
    /// configuration, never a guess.
    pub fn from_env() -> Result<BridgeConfig, RunClass> {
        let editor = std::env::var_os("UEHOST_EDITOR_CMD")
            .map(PathBuf::from)
            .ok_or_else(|| {
                RunClass::Infra(
                    "UEHOST_EDITOR_CMD is not set; the bridge never guesses a binary".to_string(),
                )
            })?;
        let work_root = std::env::var_os("UEHOST_WORK_ROOT")
            .map(PathBuf::from)
            .ok_or_else(|| RunClass::Infra("UEHOST_WORK_ROOT is not set".to_string()))?;
        let engine_root = editor
            .ancestors()
            .nth(4)
            .map(Path::to_path_buf)
            .ok_or_else(|| {
                RunClass::Infra(format!(
                    "cannot derive the engine root from {}",
                    editor.display()
                ))
            })?;
        let mut config = BridgeConfig::new(editor, work_root, engine_root);
        if let Ok(value) = std::env::var("UEHOST_TIMEOUT_S") {
            config.timeout_s = value
                .parse()
                .map_err(|_| RunClass::Infra("UEHOST_TIMEOUT_S is not an integer".to_string()))?;
        }
        if let Ok(value) = std::env::var("UEHOST_MEM_GB") {
            config.mem_gb = value
                .parse()
                .map_err(|_| RunClass::Infra("UEHOST_MEM_GB is not an integer".to_string()))?;
        }
        if let Ok(value) = std::env::var("UEHOST_OUTPUT_BYTES_MAX") {
            config.output_bytes_max = value.parse().map_err(|_| {
                RunClass::Infra("UEHOST_OUTPUT_BYTES_MAX is not an integer".to_string())
            })?;
        }
        if let Ok(value) = std::env::var("UEHOST_TRIANGLES_MAX") {
            config.triangles_max = value.parse().map_err(|_| {
                RunClass::Infra("UEHOST_TRIANGLES_MAX is not an integer".to_string())
            })?;
        }
        Ok(config)
    }
}

/// One input artefact reference in a request: a file name inside the
/// job's `inputs/` plus the sha256 the caller froze it under.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputRef {
    pub name: String,
    pub sha256: String,
}

/// A `uehost-request/1` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub version: String,
    pub operation: Operation,
    pub settings: Settings,
    pub inputs: Vec<InputRef>,
    pub engine: EnginePin,
}

/// The engine pin carried by every request (design section b).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnginePin {
    pub path: String,
    pub version: String,
    pub build: String,
}

/// The pinned engine identity of record.
pub const PIN_VERSION: &str = "5.8.0";
/// The pinned engine build string of record.
pub const PIN_BUILD: &str = "UE5-CL-0";

impl Request {
    fn canonical_json(&self) -> Result<String, RunClass> {
        // serde_json with BTreeMap-free structs serialises in field
        // order; the settings document is re-serialised from the
        // validated typed form so the request is canonical by
        // construction.
        serde_json::to_string_pretty(self)
            .map_err(|e| RunClass::Infra(format!("request does not serialise: {e}")))
    }
}

/// A frozen output artefact admitted by the bridge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrozenArtefact {
    pub name: String,
    pub path: PathBuf,
    pub sha256: String,
    pub bytes: u64,
    pub triangles: u64,
    /// Design section c: across the hosted boundary the output is
    /// frozen, not reproducible; identity downstream is its sha256.
    pub determinism: String,
}

/// The outcome of one bridge run.
#[derive(Debug)]
pub struct RunOutcome {
    pub class: RunClass,
    /// The `uehost-result/1` document.
    pub result: Value,
    /// Admitted outputs (empty unless the class is `Ok`).
    pub outputs: Vec<FrozenArtefact>,
    pub job_dir: PathBuf,
}

/// A prepared job directory.
#[derive(Debug)]
pub struct JobDir {
    pub job_id: String,
    pub path: PathBuf,
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

/// Mint a job id from time and a counter-free random-free source: the
/// request hash. Deterministic per request content plus time, bounded
/// length, filesystem-safe.
fn job_id_for(request: &Request) -> String {
    let seed = format!("{}-{}", now_ms(), request.operation.as_str());
    let digest = sha256_bytes(seed.as_bytes());
    format!("job-{}-{}", request.operation.as_str(), &digest[..16])
}

fn slim(text: &str) -> String {
    let tail_start = text.len().saturating_sub(512);
    let tail = text[tail_start..].trim().replace('\n', " ");
    tail.chars().take(512).collect()
}

fn log_tail(path: &Path) -> String {
    let Ok(mut file) = fs::File::open(path) else {
        return String::new();
    };
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).is_err() {
        return String::new();
    }
    let start = bytes.len().saturating_sub(LOG_TAIL_BYTES_MAX);
    String::from_utf8_lossy(&bytes[start..]).into_owned()
}

/// Whether an UnrealTraceServer process is currently running. The
/// bridge checks this before and after a job; a daemon the job leaked
/// is reaped by the host and recorded (design section b).
pub fn trace_daemon_running() -> bool {
    Command::new("pgrep")
        .arg("-x")
        .arg("UnrealTraceServ")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
        || Command::new("pgrep")
            .arg("-f")
            .arg("UnrealTraceServer")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
}

/// Reap a leaked UnrealTraceServer. Returns true when a kill was
/// issued. Best-effort by contract: the caller records the outcome in
/// the job record rather than failing the job over the reap itself.
pub fn reap_trace_daemon() -> bool {
    let issued = Command::new("pkill")
        .arg("-x")
        .arg("UnrealTraceServ")
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let issued_full = Command::new("pkill")
        .arg("-f")
        .arg("UnrealTraceServer")
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    issued || issued_full
}

/// One validated input: its request reference, its source path,
/// and its byte size.
pub type CheckedInput = (InputRef, PathBuf, u64);

/// Validate the inputs of a request against the caller's source
/// directory: names are plain `.glb` file names, hashes must match
/// the frozen bytes, sizes must fit the input cap.
fn validate_inputs(source_dir: &Path, inputs: &[InputRef]) -> Result<Vec<CheckedInput>, RunClass> {
    if inputs.is_empty() || inputs.len() > INPUTS_MAX {
        return Err(RunClass::Refusal(format!(
            "a job takes between 1 and {INPUTS_MAX} inputs, found {}",
            inputs.len()
        )));
    }
    let mut checked = Vec::with_capacity(inputs.len());
    for input in inputs {
        if !input.name.ends_with(".glb")
            || input.name.contains(['/', '\\'])
            || input.sha256.len() != 64
            || !input.sha256.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Err(RunClass::Refusal(format!(
                "input {} is not a plain .glb name with a sha256 reference",
                input.name
            )));
        }
        let path = source_dir.join(&input.name);
        let metadata = fs::metadata(&path)
            .map_err(|e| RunClass::Refusal(format!("input {} is not readable: {e}", input.name)))?;
        if metadata.len() > INPUT_BYTES_MAX {
            return Err(RunClass::OverCap(format!(
                "input {} exceeds the {INPUT_BYTES_MAX}-byte input cap",
                input.name
            )));
        }
        let digest = sha256_file(&path).map_err(RunClass::from)?;
        if digest != input.sha256.to_lowercase() {
            return Err(RunClass::Refusal(format!(
                "input {} hash mismatch: request pins {}, bytes hash to {digest}",
                input.name, input.sha256
            )));
        }
        checked.push((input.clone(), path, metadata.len()));
    }
    Ok(checked)
}

/// Prepare a job directory for a request whose inputs live in
/// `source_dir`: frozen inputs copied in, `request.json`, the
/// generated throwaway project, and the driver script emitted from
/// the crate templates (both hashed into the manifest).
pub fn prepare(
    config: &BridgeConfig,
    request: &Request,
    source_dir: &Path,
) -> Result<(JobDir, Vec<CheckedInput>), RunClass> {
    let checked = validate_inputs(source_dir, &request.inputs)?;
    let job_id = job_id_for(request);
    let job_path = config.work_root.join("jobs").join(&job_id);
    if job_path.exists() {
        return Err(RunClass::Infra(format!(
            "job directory {} already exists; job ids are not reused",
            job_path.display()
        )));
    }
    for sub in ["inputs", "outputs", "project", "userdir"] {
        fs::create_dir_all(job_path.join(sub))
            .map_err(|e| RunClass::Infra(format!("cannot create job directory {sub}: {e}")))?;
    }
    for (input, source, _) in &checked {
        fs::copy(source, job_path.join("inputs").join(&input.name))
            .map_err(|e| RunClass::Infra(format!("cannot freeze input {}: {e}", input.name)))?;
    }
    let request_json = request.canonical_json()?;
    fs::write(job_path.join("request.json"), &request_json)
        .map_err(|e| RunClass::Infra(format!("cannot write request.json: {e}")))?;
    fs::write(job_path.join("driver.py"), DRIVER_TEMPLATE)
        .map_err(|e| RunClass::Infra(format!("cannot emit driver.py: {e}")))?;
    fs::write(
        job_path.join("project").join("uehost_job.uproject"),
        PROJECT_TEMPLATE,
    )
    .map_err(|e| RunClass::Infra(format!("cannot emit the throwaway project: {e}")))?;
    Ok((
        JobDir {
            job_id,
            path: job_path,
        },
        checked,
    ))
}

fn write_manifest(
    job: &JobDir,
    request: &Request,
    outputs: &[FrozenArtefact],
    class: &RunClass,
) -> Result<PathBuf, RunClass> {
    let mut entries = Vec::new();
    let mut record = |dir: &Path, kind: &str| -> Result<(), RunClass> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .map_err(|e| RunClass::Infra(format!("cannot list {}: {e}", dir.display())))?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect();
        names.sort();
        for path in names {
            entries.push(json!({
                "kind": kind,
                "name": path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                "sha256": sha256_file(&path).map_err(RunClass::from)?,
                "bytes": fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
            }));
        }
        Ok(())
    };
    record(&job.path.join("inputs"), "input")?;
    record(&job.path.join("outputs"), "output")?;
    for artefact in ["request.json", "driver.py"] {
        let path = job.path.join(artefact);
        if path.exists() {
            entries.push(json!({
                "kind": "job-artefact",
                "name": artefact,
                "sha256": sha256_file(&path).map_err(RunClass::from)?,
                "bytes": fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
            }));
        }
    }
    let project = job.path.join("project").join("uehost_job.uproject");
    if project.exists() {
        entries.push(json!({
            "kind": "job-artefact",
            "name": "uehost_job.uproject",
            "sha256": sha256_file(&project).map_err(RunClass::from)?,
            "bytes": fs::metadata(&project).map(|m| m.len()).unwrap_or(0),
        }));
    }
    let manifest = json!({
        "version": "uehost-manifest/1",
        "job_id": job.job_id,
        "operation": request.operation.as_str(),
        "class": class.name(),
        "determinism": "frozen-not-reproducible",
        "outputs": outputs.iter().map(|o| json!({
            "name": o.name, "sha256": o.sha256, "bytes": o.bytes, "triangles": o.triangles,
        })).collect::<Vec<_>>(),
        "entries": entries,
    });
    let path = job.path.join("manifest.json");
    fs::write(
        &path,
        serde_json::to_string_pretty(&manifest)
            .map_err(|e| RunClass::Infra(format!("manifest does not serialise: {e}")))?,
    )
    .map_err(|e| RunClass::Infra(format!("cannot write manifest.json: {e}")))?;
    Ok(path)
}

fn quarantine_outputs(job: &JobDir) -> Option<PathBuf> {
    let outputs = job.path.join("outputs");
    let quarantine = job.path.join("quarantine");
    if fs::create_dir_all(&quarantine).is_err() {
        return None;
    }
    let mut moved_any = false;
    if let Ok(read) = fs::read_dir(&outputs) {
        for entry in read.filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.is_file() && fs::rename(&path, quarantine.join(entry.file_name())).is_ok() {
                moved_any = true;
            }
        }
    }
    moved_any.then_some(quarantine)
}

fn kill_process_group(pgid: u32) {
    // The editor is spawned as a process-group leader; killing the
    // group takes the whole tree (design section b lifetime rule).
    let _ = Command::new("kill")
        .arg("-KILL")
        .arg(format!("-{pgid}"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Run one prepared job: spawn the editor, enforce the wall-clock
/// cap, classify the outcome, freeze or quarantine the outputs, and
/// write `result.json` + `manifest.json` into the job directory.
pub fn execute(
    config: &BridgeConfig,
    request: &Request,
    job: &JobDir,
) -> Result<RunOutcome, RunClass> {
    let trace_before = trace_daemon_running();
    let log_path = job.path.join("ue.log");
    let log_file = fs::File::create(&log_path)
        .map_err(|e| RunClass::Infra(format!("cannot create ue.log: {e}")))?;
    let log_err = log_file
        .try_clone()
        .map_err(|e| RunClass::Infra(format!("cannot clone the log handle: {e}")))?;
    let user_dir = job.path.join("userdir");
    let mut command = Command::new(&config.editor_cmd);
    command
        .arg(job.path.join("project").join("uehost_job.uproject"))
        .arg(format!(
            "-ExecutePythonScript={}",
            job.path.join("driver.py").display()
        ))
        .arg("-unattended")
        .arg("-nopause")
        .arg("-nosplash")
        .arg("-nullrhi")
        .arg(format!("-UserDir={}", user_dir.display()))
        .arg("-stdout")
        .arg("-FullStdOutLogOutput")
        .env("UEHOST_JOB_DIR", &job.path)
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(log_err))
        .process_group(0);
    let mut child = command
        .spawn()
        .map_err(|e| RunClass::Infra(format!("editor spawn failed: {e}")))?;
    let pgid = child.id();
    let started = Instant::now();
    let deadline = Duration::from_secs(config.timeout_s);
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if started.elapsed() > deadline {
                    timed_out = true;
                    kill_process_group(pgid);
                    break child.wait().ok();
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(e) => {
                return Err(RunClass::Infra(format!("editor wait failed: {e}")));
            }
        }
    };
    // Reap check: a trace daemon the job leaked is killed and noted.
    let trace_after = trace_daemon_running();
    let mut trace_reaped = false;
    if trace_after && !trace_before {
        trace_reaped = reap_trace_daemon();
    }
    let elapsed_s = started.elapsed().as_secs();
    let driver_result: Option<Value> = fs::read_to_string(job.path.join("driver-result.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());

    let (class, outputs) = classify(
        config,
        job,
        timed_out,
        status.and_then(|s| s.code()),
        driver_result.as_ref(),
    );
    let result = json!({
        "version": "uehost-result/1",
        "job_id": job.job_id,
        "operation": request.operation.as_str(),
        "class": class.name(),
        "detail": class.detail(),
        "exit_code": status.and_then(|s| s.code()),
        "timed_out": timed_out,
        "elapsed_s": elapsed_s,
        "timeout_s": config.timeout_s,
        "determinism": "frozen-not-reproducible",
        "trace_daemon_before": trace_before,
        "trace_daemon_after": trace_after,
        "trace_daemon_reaped": trace_reaped,
        "driver": driver_result,
        "outputs": outputs.iter().map(|o| json!({
            "name": o.name, "sha256": o.sha256, "bytes": o.bytes,
            "triangles": o.triangles, "determinism": o.determinism,
        })).collect::<Vec<_>>(),
        "log_tail": slim(&log_tail(&log_path)),
    });
    fs::write(
        job.path.join("result.json"),
        serde_json::to_string_pretty(&result)
            .map_err(|e| RunClass::Infra(format!("result does not serialise: {e}")))?,
    )
    .map_err(|e| RunClass::Infra(format!("cannot write result.json: {e}")))?;
    write_manifest(job, request, &outputs, &class)?;
    Ok(RunOutcome {
        class,
        result,
        outputs,
        job_dir: job.path.clone(),
    })
}

fn classify(
    config: &BridgeConfig,
    job: &JobDir,
    timed_out: bool,
    exit_code: Option<i32>,
    driver_result: Option<&Value>,
) -> (RunClass, Vec<FrozenArtefact>) {
    if timed_out {
        quarantine_outputs(job);
        return (
            RunClass::OverCap(format!(
                "wall-clock cap of {} s fired; the process group was killed and reaped",
                config.timeout_s
            )),
            Vec::new(),
        );
    }
    let Some(driver) = driver_result else {
        quarantine_outputs(job);
        return (
            RunClass::Programme(format!(
                "the driver wrote no result (editor exit code {exit_code:?}); see ue.log in the job record"
            )),
            Vec::new(),
        );
    };
    let driver_status = driver.get("status").and_then(|v| v.as_str()).unwrap_or("");
    if driver_status != "ok" {
        let detail = driver
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("driver reported failure without a detail");
        let class = if driver
            .get("not_reached")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            RunClass::Programme(format!("NOT REACHED: {detail}"))
        } else {
            RunClass::Programme(slim(detail))
        };
        quarantine_outputs(job);
        return (class, Vec::new());
    }
    // Caps are checked from the GLB accessor counts before any
    // downstream parse.
    let outputs_dir = job.path.join("outputs");
    let mut artefacts = Vec::new();
    let mut total_bytes: u64 = 0;
    let mut total_triangles: u64 = 0;
    let Ok(read) = fs::read_dir(&outputs_dir) else {
        quarantine_outputs(job);
        return (
            RunClass::Programme(
                "driver reported ok but the outputs directory is unreadable".to_string(),
            ),
            Vec::new(),
        );
    };
    let mut paths: Vec<PathBuf> = read
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    paths.sort();
    for path in paths {
        let bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let triangles = match glb_triangle_count(&path) {
            Ok(count) => count,
            Err(refusal) => {
                quarantine_outputs(job);
                return (RunClass::Programme(refusal.0.clone()), Vec::new());
            }
        };
        total_bytes = total_bytes.saturating_add(bytes);
        total_triangles = total_triangles.saturating_add(triangles);
        let digest = match sha256_file(&path) {
            Ok(digest) => digest,
            Err(refusal) => return (RunClass::Infra(refusal.0), Vec::new()),
        };
        artefacts.push(FrozenArtefact {
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            path: path.clone(),
            sha256: digest,
            bytes,
            triangles,
            determinism: "frozen-not-reproducible".to_string(),
        });
    }
    if artefacts.is_empty() {
        quarantine_outputs(job);
        return (
            RunClass::Programme("driver reported ok but produced no outputs".to_string()),
            Vec::new(),
        );
    }
    if total_bytes > config.output_bytes_max || total_triangles > config.triangles_max {
        quarantine_outputs(job);
        return (
            RunClass::OverCap(format!(
                "outputs total {total_bytes} bytes / {total_triangles} triangles against caps of {} bytes / {} triangles",
                config.output_bytes_max, config.triangles_max
            )),
            Vec::new(),
        );
    }
    (RunClass::Ok, artefacts)
}

/// Run a complete job from a settings document and a source directory
/// of input GLBs: validate in Rust (REFUSAL before spawn), prepare,
/// execute, classify.
pub fn run(
    config: &BridgeConfig,
    settings_document: &Value,
    source_dir: &Path,
    input_names: &[String],
) -> Result<RunOutcome, RunClass> {
    let settings = validate_settings(settings_document).map_err(RunClass::from)?;
    let mut inputs = Vec::with_capacity(input_names.len());
    for name in input_names {
        let path = source_dir.join(name);
        let digest = sha256_file(&path).map_err(RunClass::from)?;
        inputs.push(InputRef {
            name: name.clone(),
            sha256: digest,
        });
    }
    let request = Request {
        version: "uehost-request/1".to_string(),
        operation: settings.operation,
        settings,
        inputs,
        engine: EnginePin {
            path: config.editor_cmd.display().to_string(),
            version: PIN_VERSION.to_string(),
            build: PIN_BUILD.to_string(),
        },
    };
    let (job, _checked) = prepare(config, &request, source_dir)?;
    execute(config, &request, &job)
}

/// Typed constructor for the `merge` operation over
/// [`run`]. There is no free-form entry point: the driver operation
/// set is the closed list in the design.
pub fn merge(
    config: &BridgeConfig,
    settings_document: &Value,
    source_dir: &Path,
    input_names: &[String],
) -> Result<RunOutcome, RunClass> {
    let settings = validate_settings(settings_document).map_err(RunClass::from)?;
    if settings.operation != Operation::Merge {
        return Err(RunClass::Refusal(
            "merge() requires a moc-settings/1 document with operation \"merge\"".to_string(),
        ));
    }
    if input_names.len() < 2 {
        return Err(RunClass::Refusal(
            "merge requires at least two input meshes".to_string(),
        ));
    }
    run(config, settings_document, source_dir, input_names)
}

/// Typed constructor for the `optimize` operation over [`run`].
pub fn optimize(
    config: &BridgeConfig,
    settings_document: &Value,
    source_dir: &Path,
    input_names: &[String],
) -> Result<RunOutcome, RunClass> {
    let settings = validate_settings(settings_document).map_err(RunClass::from)?;
    if settings.operation != Operation::Optimize {
        return Err(RunClass::Refusal(
            "optimize() requires a moc-settings/1 document with operation \"optimize\"".to_string(),
        ));
    }
    if input_names.len() != 1 {
        return Err(RunClass::Refusal(
            "optimize requires exactly one input mesh (plus the optional decimator input)"
                .to_string(),
        ));
    }
    // The decimator input, when enabled, rides along as a second
    // frozen input; the driver distinguishes it by name.
    let mut names = input_names.to_vec();
    if let Some(optimize) = &settings.optimize
        && optimize.decimator.enabled
        && let Some(shape) = &optimize.decimator.shape_input
        && !names.contains(shape)
    {
        names.push(shape.clone());
    }
    run(config, settings_document, source_dir, &names)
}

#[cfg(test)]
mod tests {
    use super::{BridgeConfig, Operation, merge, optimize};
    use crate::settings::default_settings;
    use std::path::PathBuf;

    fn config() -> BridgeConfig {
        BridgeConfig::new(
            PathBuf::from("/nonexistent/UnrealEditor-Cmd"),
            PathBuf::from("/nonexistent/work"),
            PathBuf::from("/nonexistent"),
        )
    }

    #[test]
    fn merge_constructor_refuses_an_optimize_document() {
        let document =
            serde_json::to_value(default_settings(Operation::Optimize)).expect("serialise");
        let err = merge(
            &config(),
            &document,
            PathBuf::from(".").as_path(),
            &["a.glb".to_string(), "b.glb".to_string()],
        )
        .expect_err("wrong operation must refuse");
        assert_eq!(err.name(), "REFUSAL");
    }

    #[test]
    fn optimize_constructor_refuses_two_primary_inputs() {
        let document =
            serde_json::to_value(default_settings(Operation::Optimize)).expect("serialise");
        let err = optimize(
            &config(),
            &document,
            PathBuf::from(".").as_path(),
            &["a.glb".to_string(), "b.glb".to_string()],
        )
        .expect_err("two inputs must refuse");
        assert_eq!(err.name(), "REFUSAL");
    }
}

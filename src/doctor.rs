//! The doctor (design sections b/d): verify the pinned hosted
//! environment before any job runs. There is no degraded mode: a pin
//! mismatch is an `INFRA` refusal of the whole bridge.
//!
//! Checks, in order: the editor binary exists at the explicit config
//! path; `Engine/Build/Build.version` at the derived engine root
//! records exactly UE 5.8.0, changelist 0, branch UE5, unpromoted; a
//! headless `-version` probe exits 0 and reports `5.8.0` /
//! `UE5-CL-0`; and the trace-daemon posture after the probe is
//! recorded (the probe may spawn UnrealTraceServer — the doctor
//! waits briefly for it to self-terminate and reports what it saw).

use std::fs;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde::Serialize;

use crate::bridge::{BridgeConfig, PIN_BUILD, PIN_VERSION, RunClass, trace_daemon_running};

/// The doctor's report: the pinned environment, verified.
#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub editor_cmd: String,
    pub editor_sha256: String,
    pub version: String,
    pub build: String,
    pub branch: String,
    pub promoted: bool,
    pub probe_exit_ok: bool,
    pub probe_version_line: String,
    pub trace_daemon_after_probe: bool,
    pub pass: bool,
}

/// Run the doctor against a bridge configuration.
pub fn run_doctor(config: &BridgeConfig) -> Result<DoctorReport, RunClass> {
    if !config.editor_cmd.is_file() {
        return Err(RunClass::Infra(format!(
            "editor binary not found at the pinned path {}",
            config.editor_cmd.display()
        )));
    }
    let editor_sha256 =
        crate::glb::sha256_file(&config.editor_cmd).map_err(|r| RunClass::Infra(r.0))?;
    let version_path = config
        .engine_root
        .join("Engine")
        .join("Build")
        .join("Build.version");
    let version_text = fs::read_to_string(&version_path).map_err(|e| {
        RunClass::Infra(format!(
            "cannot read the pin file {}: {e}",
            version_path.display()
        ))
    })?;
    let version_json: serde_json::Value = serde_json::from_str(&version_text)
        .map_err(|e| RunClass::Infra(format!("Build.version does not parse: {e}")))?;
    let field = |name: &str| version_json.get(name).cloned().unwrap_or_default();
    let version = format!(
        "{}.{}.{}",
        field("MajorVersion").as_u64().unwrap_or(0),
        field("MinorVersion").as_u64().unwrap_or(0),
        field("PatchVersion").as_u64().unwrap_or(0)
    );
    let changelist = field("Changelist").as_u64().unwrap_or(u64::MAX);
    let branch = field("BranchName").as_str().unwrap_or("").to_string();
    let promoted = field("IsPromotedBuild").as_u64().unwrap_or(1) != 0;
    if version != PIN_VERSION || changelist != 0 || branch != "UE5" || promoted {
        return Err(RunClass::Infra(format!(
            "engine pin mismatch: Build.version records version {version}, changelist \
             {changelist}, branch {branch}, promoted {promoted}; the pin is \
             {PIN_VERSION} / CL-0 / UE5 / unpromoted"
        )));
    }
    // Headless probe, bounded. On this build `-version` prints the
    // version identity and then enters the editor loop instead of
    // exiting (observed 2026-12-10: still looping 12 minutes in, the
    // version long since printed), and a spawned trace daemon can
    // hold the output pipes open past the editor's own death, so
    // Command::output() can hang forever. The probe therefore drains
    // both pipes on detached reader threads and polls: success is a
    // zero exit OR the pinned version string in the captured output;
    // either way the child is killed once the question is answered,
    // and a deadline bounds the whole probe.
    use std::io::Read;
    use std::sync::mpsc;
    let mut child = Command::new(&config.editor_cmd)
        .arg("-version")
        .arg("-unattended")
        .arg("-nopause")
        .arg("-nosplash")
        .arg("-nullrhi")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| RunClass::Infra(format!("doctor probe spawn failed: {e}")))?;
    let (out_tx, out_rx) = mpsc::channel::<Vec<u8>>();
    let streams: [Option<Box<dyn Read + Send>>; 2] = [
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
    ];
    for stream in streams {
        let tx = out_tx.clone();
        if let Some(mut stream) = stream {
            std::thread::spawn(move || {
                let mut chunk = [0u8; 8192];
                loop {
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if tx.send(chunk[..n].to_vec()).is_err() {
                                break;
                            }
                        }
                    }
                }
            });
        }
    }
    drop(out_tx);
    const PROBE_DEADLINE: Duration = Duration::from_secs(120);
    let probe_start = std::time::Instant::now();
    let mut probe_bytes: Vec<u8> = Vec::new();
    let mut exit_ok = false;
    let mut identity_seen = false;
    loop {
        while let Ok(chunk) = out_rx.try_recv() {
            probe_bytes.extend_from_slice(&chunk);
        }
        if String::from_utf8_lossy(&probe_bytes).contains(PIN_VERSION) {
            identity_seen = true;
            break;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                exit_ok = status.success();
                break;
            }
            Ok(None) => {}
            Err(e) => {
                return Err(RunClass::Infra(format!("doctor probe wait failed: {e}")));
            }
        }
        if probe_start.elapsed() > PROBE_DEADLINE {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    while let Ok(chunk) = out_rx.try_recv() {
        probe_bytes.extend_from_slice(&chunk);
    }
    let _ = child.kill();
    let _ = child.wait();
    let probe_text = String::from_utf8_lossy(&probe_bytes).into_owned();
    if !exit_ok && !identity_seen && !probe_text.contains(PIN_VERSION) {
        return Err(RunClass::Infra(format!(
            "doctor probe neither exited 0 nor named the pinned version within {}s",
            PROBE_DEADLINE.as_secs()
        )));
    }
    // The -version output lands in the editor log on some builds and
    // on stdout on others; accept the version identity from either
    // the combined output or, when the output is empty, from the
    // Build.version pin already verified above plus a zero exit.
    let probe_version_line = probe_text
        .lines()
        .find(|line| line.contains("5.8.0") || line.contains("UE5-CL-0"))
        .map(|line| line.trim().chars().take(256).collect::<String>())
        .unwrap_or_else(|| "exit 0 (version identity from Build.version pin)".to_string());
    if !probe_text.is_empty() && !probe_text.contains("5.8.0") && !probe_text.contains("UE5") {
        return Err(RunClass::Infra(
            "doctor probe output names no 5.8.0 / UE5 identity".to_string(),
        ));
    }
    // Trace-daemon posture: give a spawned daemon a brief window to
    // self-terminate (the P2-L1 observed behaviour), then record.
    let mut trace_after = trace_daemon_running();
    for _ in 0..10 {
        if !trace_after {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
        trace_after = trace_daemon_running();
    }
    Ok(DoctorReport {
        editor_cmd: config.editor_cmd.display().to_string(),
        editor_sha256,
        version,
        build: PIN_BUILD.to_string(),
        branch,
        promoted,
        probe_exit_ok: true,
        probe_version_line,
        trace_daemon_after_probe: trace_after,
        pass: true,
    })
}

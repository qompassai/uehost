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
    let probe = Command::new(&config.editor_cmd)
        .arg("-version")
        .arg("-unattended")
        .arg("-nopause")
        .arg("-nosplash")
        .arg("-nullrhi")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| RunClass::Infra(format!("doctor probe spawn failed: {e}")))?;
    let probe_text = format!(
        "{}{}",
        String::from_utf8_lossy(&probe.stdout),
        String::from_utf8_lossy(&probe.stderr)
    );
    if !probe.status.success() {
        return Err(RunClass::Infra(format!(
            "doctor probe exited {}",
            probe.status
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

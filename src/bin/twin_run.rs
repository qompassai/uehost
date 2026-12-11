//! The twin-run measurement harness (design section c): run one job
//! twice through the bridge and report whether the two frozen outputs
//! are byte-identical. This harness only measures — the determinism
//! verdict is recorded by P2-L3, not asserted here.
//!
//! Usage: `twin_run <merge|optimize> <settings.json> <input.glb>...`
//! Exit code 0 when both runs completed (whatever the byte verdict),
//! 1 when a run itself failed.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use uehost_core::bridge::BridgeConfig;
use uehost_core::{merge, optimize};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 3 {
        eprintln!("usage: twin_run <merge|optimize> <settings.json> <input.glb>...");
        return ExitCode::from(2);
    }
    let operation = args[0].clone();
    let settings_text = match std::fs::read_to_string(&args[1]) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("cannot read settings {}: {e}", args[1]);
            return ExitCode::FAILURE;
        }
    };
    let document: serde_json::Value = match serde_json::from_str(&settings_text) {
        Ok(document) => document,
        Err(e) => {
            eprintln!("settings do not parse: {e}");
            return ExitCode::FAILURE;
        }
    };
    let first_path = PathBuf::from(&args[2]);
    let dir = first_path
        .parent()
        .map(Path::to_path_buf)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."));
    let names: Vec<String> = args[2..]
        .iter()
        .map(|p| {
            Path::new(p)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
        .collect();
    let config = match BridgeConfig::from_env() {
        Ok(config) => config,
        Err(class) => {
            eprintln!("{class}");
            return ExitCode::FAILURE;
        }
    };
    let run_once = |config: &BridgeConfig| {
        if operation == "merge" {
            merge(config, &document, &dir, &names)
        } else {
            optimize(config, &document, &dir, &names)
        }
    };
    let first = match run_once(&config) {
        Ok(outcome) => outcome,
        Err(class) => {
            eprintln!("first run refused: {class}");
            return ExitCode::FAILURE;
        }
    };
    let second = match run_once(&config) {
        Ok(outcome) => outcome,
        Err(class) => {
            eprintln!("second run refused: {class}");
            return ExitCode::FAILURE;
        }
    };
    let mut pairs = Vec::new();
    let mut all_identical = first.class.name() == "OK" && second.class.name() == "OK";
    for (a, b) in first.outputs.iter().zip(second.outputs.iter()) {
        let identical = a.sha256 == b.sha256 && a.name == b.name;
        all_identical = all_identical && identical;
        pairs.push(serde_json::json!({
            "name": a.name,
            "first_sha256": a.sha256,
            "second_sha256": b.sha256,
            "byte_identical": identical,
        }));
    }
    if first.outputs.len() != second.outputs.len() {
        all_identical = false;
    }
    let report = serde_json::json!({
        "version": "uehost-twin-run/1",
        "operation": operation,
        "first_class": first.class.name(),
        "second_class": second.class.name(),
        "first_job_dir": first.job_dir.display().to_string(),
        "second_job_dir": second.job_dir.display().to_string(),
        "outputs": pairs,
        "byte_identical": all_identical,
        "determinism_label": "frozen-not-reproducible",
        "note": "measurement only; the verdict of record is P2-L3's",
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&report).unwrap_or_default()
    );
    if first.class.name() == "OK" && second.class.name() == "OK" {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

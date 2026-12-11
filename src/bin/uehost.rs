//! The `uehost` CLI: the hand-drivable face of uehost-core
//! (dual-usability — the same operations are reachable through code
//! and by hand from a settings JSON document).
//!
//! Subcommands: `doctor`, `merge <settings.json> <input.glb>...`,
//! `optimize <settings.json> <input.glb>`, `defaults <merge|optimize>`.
//! Configuration comes from the environment contract
//! (`UEHOST_EDITOR_CMD`, `UEHOST_WORK_ROOT`, caps) — never a guess.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use uehost_core::bridge::BridgeConfig;
use uehost_core::settings::Operation;
use uehost_core::{default_settings, merge, optimize, run_doctor};

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  uehost doctor\n  uehost defaults <merge|optimize>\n  \
         uehost merge <settings.json> <input.glb> <input.glb> [...]\n  \
         uehost optimize <settings.json> <input.glb>"
    );
    ExitCode::from(2)
}

fn split_inputs(paths: &[String]) -> Result<(PathBuf, Vec<String>), String> {
    let first = paths.first().ok_or("no inputs given")?;
    let dir = Path::new(first)
        .parent()
        .map(Path::to_path_buf)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."));
    let mut names = Vec::with_capacity(paths.len());
    for path in paths {
        let name = Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| format!("input {path} has no file name"))?;
        if Path::new(path).parent() != Some(dir.as_path()) {
            return Err("all inputs must live in one directory".to_string());
        }
        names.push(name);
    }
    Ok((dir, names))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first() else {
        return usage();
    };
    match command.as_str() {
        "defaults" => {
            let operation = match args.get(1).map(String::as_str) {
                Some("merge") => Operation::Merge,
                Some("optimize") => Operation::Optimize,
                _ => return usage(),
            };
            match serde_json::to_string_pretty(&default_settings(operation)) {
                Ok(text) => {
                    println!("{text}");
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("defaults do not serialise: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        "doctor" => {
            let config = match BridgeConfig::from_env() {
                Ok(config) => config,
                Err(class) => {
                    eprintln!("{class}");
                    return ExitCode::FAILURE;
                }
            };
            match run_doctor(&config) {
                Ok(report) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&report).unwrap_or_default()
                    );
                    ExitCode::SUCCESS
                }
                Err(class) => {
                    eprintln!("{class}");
                    ExitCode::FAILURE
                }
            }
        }
        "merge" | "optimize" => {
            if args.len() < 3 {
                return usage();
            }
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
            let (dir, names) = match split_inputs(&args[2..]) {
                Ok(pair) => pair,
                Err(e) => {
                    eprintln!("{e}");
                    return usage();
                }
            };
            let config = match BridgeConfig::from_env() {
                Ok(config) => config,
                Err(class) => {
                    eprintln!("{class}");
                    return ExitCode::FAILURE;
                }
            };
            let outcome = if command == "merge" {
                merge(&config, &document, &dir, &names)
            } else {
                optimize(&config, &document, &dir, &names)
            };
            match outcome {
                Ok(outcome) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&outcome.result).unwrap_or_default()
                    );
                    if outcome.class.name() == "OK" {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::FAILURE
                    }
                }
                Err(class) => {
                    eprintln!("{class}");
                    ExitCode::FAILURE
                }
            }
        }
        _ => usage(),
    }
}

//! Fixture tests: the doctor's INFRA refusal on a wrong pin, and the
//! bridge's refusal paths that must fire before any spawn.

use std::fs;
use std::path::PathBuf;

use uehost_core::bridge::BridgeConfig;
use uehost_core::run_doctor;

fn fixture_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("uehost-fixture-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("Engine").join("Build")).expect("fixture dirs");
    dir
}

#[test]
fn doctor_refuses_a_wrong_pin_fixture() {
    // A fake engine root whose Build.version records UE 5.5 / CL-12345:
    // the doctor must refuse with INFRA before trusting anything else.
    let root = fixture_dir("wrong-pin");
    let editor = root.join("UnrealEditor-Cmd");
    fs::write(&editor, b"#!/bin/sh\nexit 0\n").expect("fake editor");
    fs::write(
        root.join("Engine").join("Build").join("Build.version"),
        r#"{"MajorVersion": 5, "MinorVersion": 5, "PatchVersion": 0,
            "Changelist": 12345, "IsLicenseeVersion": 0,
            "IsPromotedBuild": 1, "BranchName": "UE5"}"#,
    )
    .expect("fake Build.version");
    let config = BridgeConfig::new(editor, root.join("work"), root.clone());
    let err = run_doctor(&config).expect_err("a wrong pin must refuse");
    assert_eq!(err.name(), "INFRA", "wrong pin is INFRA, got {err}");
    assert!(
        err.detail().unwrap_or("").contains("pin mismatch"),
        "unexpected detail: {err}"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn doctor_refuses_a_missing_binary() {
    let root = fixture_dir("missing");
    let config = BridgeConfig::new(root.join("no-such-editor"), root.join("work"), root.clone());
    let err = run_doctor(&config).expect_err("a missing binary must refuse");
    assert_eq!(err.name(), "INFRA");
    let _ = fs::remove_dir_all(&root);
}

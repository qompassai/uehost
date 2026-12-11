//! `uehost-core` — the UE host bridge shared core (UE-HOST-DESIGN
//! sections b–d, as amended 2026-12-10 on P2-L1 evidence).
//!
//! The estate hosts Unreal Engine whole, the way lumen-geofunc hosts
//! Blender: the geometry kernels (static-mesh merge via
//! MergeStaticMeshActors; GeometryScript simplify / hidden-triangle
//! removal / boolean) run inside the pinned hosted editor via its own
//! editor libraries (the core-waiver), driven by this crate's Python
//! driver template. Everything else — `moc-settings/1` validation,
//! the doctor's pin check, the per-job subprocess lifecycle, caps,
//! hashing/freezing, and failure classification — is estate Rust in
//! this crate.
//!
//! The crate is a self-contained shared core on the boneguide
//! pattern: own `Cargo.toml`, own lockfile, own toolchain pin,
//! `publish = false`, not a workspace member of either engine. Lumen
//! and torogao each bundle a byte-identical vendored copy; neither
//! engine gains a dependency on the other.
//!
//! Determinism (design section c): across the hosted boundary the
//! output is **frozen-not-reproducible** — run once, freeze, hash;
//! identity downstream is the frozen artefact's sha256, never a
//! re-run. The twin-run harness (`src/bin/twin_run.rs`) measures the
//! boundary; P2-L3 records its verdict.
#![forbid(unsafe_code)]

pub mod bridge;
pub mod doctor;
pub mod glb;
pub mod settings;

pub use bridge::{
    BridgeConfig, FrozenArtefact, InputRef, JobDir, Refusal, Request, RunClass, RunOutcome,
    execute, merge, optimize, prepare, run,
};
pub use doctor::{DoctorReport, run_doctor};
pub use settings::{Operation, Settings, default_settings, validate_settings};

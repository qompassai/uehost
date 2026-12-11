# uehost-core

The UE host bridge shared core (UE-HOST-DESIGN §§b–d, amended
2026-12-10 on P2-L1 evidence). Self-contained crate on the boneguide
pattern: own `Cargo.toml`/lockfile/toolchain pin, `publish = false`,
not a workspace member. Crate of record until Phase 3 installs it
under `/opt/uehost` (Owner sudo act; the staging layout for that
install is `staging/opt-uehost/`).

What it does:

- `moc-settings/1` — two operations only, `merge` and `optimize`,
  with settings blocks at the verbatim P2-L1 defaults
  (`MOC-EVIDENCE-P2L1.md` §5.1/§5.2). Validation is Rust, before
  spawn; `save.overwrite` is never permitted (estate override).
- Doctor — pin check on the hosted editor: explicit
  `UEHOST_EDITOR_CMD` path, `Build.version` = UE 5.8.0 / CL-0 / UE5 /
  unpromoted, headless `-version` probe, trace-daemon posture.
- Bridge — per-job `UnrealEditor-Cmd` subprocess (process-group
  child, dedicated `-UserDir`, generated throwaway `.uproject`,
  driver script emitted from `templates/`), wall/output caps,
  timeout kill + reap, trace-daemon check/reap, partial outputs
  quarantined by move, sha256 manifest of every input/output,
  failure classes INFRA / PROGRAMME / REFUSAL / OVER-CAP never
  merged. Outputs are frozen artefacts labelled
  `determinism: frozen-not-reproducible`.
- Typed constructors `merge(...)` / `optimize(...)` over `run()`.
  No free-form "run arbitrary Python" entry point exists.
- `twin_run` bin — the twin-run measurement harness (runs one job
  twice, reports byte-identity; the verdict is P2-L3's to record).

The kernels are UE's own editor libraries, driven by the crate's
Python driver template (Interchange GLB import →
MergeStaticMeshActors / GeometryScript simplify + hidden triangles +
boolean → GLB export). Scatter is an unadapted remainder (G-2) and
is out of scope entirely.

Hand use (dual-usability): `uehost defaults merge > settings.json`,
edit the JSON, then
`UEHOST_EDITOR_CMD=... UEHOST_WORK_ROOT=... uehost merge settings.json a.glb b.glb`.

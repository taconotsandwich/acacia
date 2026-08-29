use std::time::Duration;

use crate::verify::{EvidencePolicy, Step};

// Every wasm32 step passes this directory so an ambient `CARGO_TARGET_DIR`
// cannot route the cdylib somewhere the workspace-relative reset and tripwire
// steps never look -- there the `rm -f` would pass vacuously and the tripwire
// would grep bytes no build in this run produced. The checks share the builds'
// directory on purpose, so they reuse its dependency artifacts.
const RUNTIME_WASM32_TARGET_DIR: &str = "target/acacia-dev/runtime-wasm32";

const RUNTIME_WASM32_CDYLIB: &str =
    "target/acacia-dev/runtime-wasm32/wasm32-unknown-unknown/debug/acacia_runtime.wasm";

pub(super) fn runtime_check_steps() -> Vec<Step> {
    vec![
        Step::command(
            "isolation.runtime-wasm-featureless-check",
            "runtime wasm32 featureless check",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia-runtime",
                "--no-default-features",
                "--target",
                "wasm32-unknown-unknown",
                "--target-dir",
                RUNTIME_WASM32_TARGET_DIR,
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "isolation.runtime-wasm-window-check",
            "runtime wasm32 render-neutral check",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia-runtime",
                "--no-default-features",
                "--target",
                "wasm32-unknown-unknown",
                "--target-dir",
                RUNTIME_WASM32_TARGET_DIR,
                "--features",
                "acacia-window",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "isolation.runtime-wasm-render-check",
            "runtime wasm32 combined render check",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia-runtime",
                "--no-default-features",
                "--target",
                "wasm32-unknown-unknown",
                "--target-dir",
                RUNTIME_WASM32_TARGET_DIR,
                "--features",
                "acacia-rendering2d,acacia-rendering3d,acacia-window",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(600)),
    ]
}

// These full builds select the cdylib wrapper that produces the artifact
// the tripwire greps and the runtime package whose wasm32 `[[bin]]` stub
// guards the `--export-dynamic` keying in acacia-runtime/build.rs's
// `main`. A host-cfg regression there hands rust-lld's wasm flavor a
// GNU-ld flag and fails exactly this link, though only when verify runs
// on a Linux host. Each build is preceded by an artifact reset so its
// tripwire cannot pass against stale bytes from an earlier build under
// `--keep-going`.
pub(super) fn web_build_steps() -> Vec<Step> {
    vec![
        runtime_wasm32_artifact_reset_step(
            "isolation.runtime-wasm-web-reset",
            "runtime wasm32 web-entry artifact reset",
        ),
        Step::command(
            "isolation.runtime-wasm-web-build",
            "runtime wasm32 web-entry build",
            "cargo",
            vec![
                "build",
                "-p",
                "acacia-runtime-cdylib",
                "-p",
                "acacia-runtime",
                "--no-default-features",
                "--target",
                "wasm32-unknown-unknown",
                "--target-dir",
                RUNTIME_WASM32_TARGET_DIR,
                "--features",
                "acacia-runtime/acacia-rendering2d,acacia-runtime/acacia-window",
            ],
        )
        .with_artifact_evidence()
        .producing_workspace_artifact(RUNTIME_WASM32_CDYLIB)
        .with_timeout(Duration::from_secs(600)),
        runtime_wasm32_export_tripwire_step(
            "isolation.runtime-wasm-web-tripwire",
            "runtime wasm32 web-entry export tripwire",
        ),
        runtime_wasm32_artifact_reset_step(
            "isolation.runtime-wasm-scaffold-reset",
            "runtime wasm32 scaffold web artifact reset",
        ),
        Step::command(
            "isolation.runtime-wasm-scaffold-build",
            "runtime wasm32 scaffold web build",
            "cargo",
            vec![
                "build",
                "-p",
                "acacia-runtime-cdylib",
                "-p",
                "acacia-runtime",
                "--no-default-features",
                "--target",
                "wasm32-unknown-unknown",
                "--target-dir",
                RUNTIME_WASM32_TARGET_DIR,
                "--features",
                "acacia-runtime/acacia-rendering3d,acacia-runtime/acacia-window",
            ],
        )
        .with_artifact_evidence()
        .producing_workspace_artifact(RUNTIME_WASM32_CDYLIB)
        .with_timeout(Duration::from_secs(600)),
        runtime_wasm32_export_tripwire_step(
            "isolation.runtime-wasm-scaffold-tripwire",
            "runtime wasm32 scaffold web export tripwire",
        ),
    ]
}

// Both wasm32 web builds write the same artifact path with different feature
// sets, and a build that fails before relinking would otherwise leave the
// previous build's bytes for the paired tripwire to grep. Deleting the
// artifact first makes each tripwire attest its own build: after a failed
// build the file is absent and `grep` exits nonzero (missing file), so the
// tripwire fails loudly even under `--keep-going`.
fn runtime_wasm32_artifact_reset_step(id: &'static str, name: &'static str) -> Step {
    Step::command(id, name, "rm", vec!["-f", RUNTIME_WASM32_CDYLIB])
        .no_cache()
        .with_timeout(Duration::from_secs(30))
}

// `cargo check` cannot catch a silently-excluded module: if a cfg predicate
// wrongly drops `mod web` (and its re-exports), the compile still succeeds
// with zero errors because nothing else in the crate references those
// symbols. Only inspecting the linked artifact can catch that regression
// class -- which is how it was originally found (`cargo build` + `strings`
// on the .wasm). This asserts the one load-bearing export name
// (`acacia_runtime_run_web`); the paired bridge alloc/free exports live in
// the same cfg-gated module, so their presence is all-or-nothing with it.
fn runtime_wasm32_export_tripwire_step(id: &'static str, name: &'static str) -> Step {
    Step::command(
        id,
        name,
        "grep",
        vec!["-q", "-a", "acacia_runtime_run_web", RUNTIME_WASM32_CDYLIB],
    )
    .with_artifact_evidence()
    .requiring_workspace_artifact(RUNTIME_WASM32_CDYLIB)
    .with_timeout(Duration::from_secs(30))
}

pub(crate) fn feature_isolation_steps() -> Vec<Step> {
    let steps = vec![
        Step::command(
            "isolation.import-cli-default-check",
            "import CLI default-feature all-target check",
            "cargo",
            vec!["check", "--all-targets", "-p", "acacia-import-cli"],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(600)),
        import_cli_default_negative_test_step(),
        Step::command(
            "isolation.import-default-check",
            "import default-feature all-target check",
            "cargo",
            vec!["check", "--all-targets", "-p", "acacia-import"],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "isolation.editor-default-check",
            "editor default-feature all-target check",
            "cargo",
            vec!["check", "--all-targets", "-p", "acacia-editor"],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "isolation.editor-shell-default-check",
            "editor shell default-feature all-target check",
            "cargo",
            vec!["check", "--all-targets", "-p", "acacia-editor-shell"],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(600)),
        node_featureless_test_step(),
        Step::command(
            "isolation.vfx-featureless-build",
            "vfx no-default-features build",
            "cargo",
            vec!["build", "-p", "acacia-vfx", "--no-default-features"],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "isolation.post-featureless-build",
            "post no-default-features build",
            "cargo",
            vec!["build", "-p", "acacia-post", "--no-default-features"],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "isolation.terrain-featureless-build",
            "terrain no-default-features build",
            "cargo",
            vec!["build", "-p", "acacia-terrain", "--no-default-features"],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "isolation.terrain-runtime-build",
            "terrain runtime-only build",
            "cargo",
            vec![
                "build",
                "-p",
                "acacia-terrain",
                "--no-default-features",
                "--features",
                "runtime",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "isolation.cloth-runtime-build",
            "cloth runtime-only build",
            "cargo",
            vec![
                "build",
                "-p",
                "acacia-cloth",
                "--no-default-features",
                "--features",
                "runtime",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "isolation.gltf-featureless-build",
            "gltf no-default-features build",
            "cargo",
            vec!["build", "-p", "acacia-gltf", "--no-default-features"],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "isolation.fbx-featureless-build",
            "fbx no-default-features build",
            "cargo",
            vec!["build", "-p", "acacia-fbx", "--no-default-features"],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "isolation.obj-featureless-build",
            "obj no-default-features build",
            "cargo",
            vec!["build", "-p", "acacia-obj", "--no-default-features"],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "isolation.runtime-featureless-build",
            "runtime no-default-features build",
            "cargo",
            vec!["build", "-p", "acacia-runtime", "--no-default-features"],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "isolation.tween-ffi-test-compile",
            "tween FFI test compile",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-tween",
                "--no-default-features",
                "--features",
                "ffi,dimension-3d",
                "--test",
                "ffi",
                "--no-run",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "isolation.scripting-ffi-2d-build",
            "scripting-ffi 2D-only physics build",
            "cargo",
            vec![
                "build",
                "-p",
                "acacia-scripting-ffi",
                "--no-default-features",
                "--features",
                "acacia-physics2d",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "isolation.scripting-ffi-3d-build",
            "scripting-ffi 3D-only physics build",
            "cargo",
            vec![
                "build",
                "-p",
                "acacia-scripting-ffi",
                "--no-default-features",
                "--features",
                "acacia-physics3d",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "isolation.editor-runtime-2d-check",
            "editor-runtime 2D-only physics check",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia-editor-runtime",
                "--no-default-features",
                "--features",
                "editor-package-acacia-editor,editor-package-acacia-physics2d",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "isolation.editor-runtime-3d-check",
            "editor-runtime 3D-only physics check",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia-editor-runtime",
                "--no-default-features",
                "--features",
                "editor-package-acacia-editor,editor-package-acacia-physics3d",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "isolation.editor-runtime-render-check",
            "editor-runtime render-only check",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia-editor-runtime",
                "--no-default-features",
                "--features",
                "editor-package-acacia-editor,editor-package-acacia-rendering",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "isolation.editor-shell-render-check",
            "editor-shell render-only check",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia-editor-shell",
                "--no-default-features",
                "--features",
                "editor-package-acacia-editor,editor-package-acacia-rendering",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(300)),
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
        Step::command(
            "isolation.engine-no-std-aarch64-check",
            "engine no_std aarch64 check",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia",
                "-p",
                "acacia-script-rs",
                "-p",
                "acacia-scripting-core",
                "-p",
                "acacia-dylib",
                "-p",
                "acacia-boot",
                "-p",
                "acacia-boot-linkcheck",
                "--no-default-features",
                "--features",
                "acacia-script-rs/plugin,acacia-boot/bare",
                "--target",
                "aarch64-unknown-none",
                "-j4",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(600)),
        libtest_step(
            "isolation.engine-no-std-bare-linkcheck",
            "engine no_std bare linkcheck",
            vec![
                "test",
                "-p",
                "acacia-boot-linkcheck",
                "--features",
                "bare",
                "--test",
                "bare_link",
                "-j4",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-boot-linkcheck",
                CargoTestTarget::IntegrationTest("bare_link"),
            )],
        )
        .with_timeout(Duration::from_secs(900)),
        libtest_step(
            "isolation.engine-no-std-qemu-boot",
            "engine no_std QEMU boot",
            vec![
                "test",
                "-p",
                "acacia-boot-linkcheck",
                "--features",
                "bare",
                "--test",
                "qemu_boot",
                "-j4",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-boot-linkcheck",
                CargoTestTarget::IntegrationTest("qemu_boot"),
            )
            .unix_only()],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(900)),
        libtest_step(
            "isolation.engine-no-std-desktop-probe",
            "engine no_std desktop probe",
            vec![
                "test",
                "-p",
                "acacia-boot-linkcheck",
                "--features",
                "desktop",
                "--test",
                "desktop_probe",
                "-j4",
            ],
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "acacia-boot-linkcheck",
                CargoTestTarget::IntegrationTest("desktop_probe"),
            )
            .unix_only()],
        )
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(900)),
        // These full builds select the cdylib wrapper that produces the artifact
        // the tripwire greps and the runtime package whose wasm32 `[[bin]]` stub
        // guards the `--export-dynamic` keying in acacia-runtime/build.rs's
        // `main`. A host-cfg regression there hands rust-lld's wasm flavor a
        // GNU-ld flag and fails exactly this link, though only when verify runs
        // on a Linux host. Each build is preceded by an artifact reset so its
        // tripwire cannot pass against stale bytes from an earlier build under
        // `--keep-going`.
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
        nostd_host_reset_step(
            "isolation.nostd-host-desktop-reset",
            "no_std desktop host probe reset",
            NOSTD_HOST_DESKTOP_OUT,
        ),
        Step::command(
            "isolation.nostd-host-desktop-build",
            "no_std desktop host end-to-end build",
            "cargo",
            vec![
                "run",
                "-p",
                "acacia-dev",
                "--",
                "nostd-host-probe",
                "desktop",
                "--out",
                NOSTD_HOST_DESKTOP_OUT,
            ],
        )
        .with_artifact_evidence()
        .producing_workspace_artifact(NOSTD_HOST_DESKTOP_RECEIPT)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(1_800)),
        nostd_host_receipt_tripwire_step(
            "isolation.nostd-host-desktop-tripwire",
            "no_std desktop host receipt tripwire",
            NOSTD_HOST_DESKTOP_RECEIPT,
        ),
        nostd_host_reset_step(
            "isolation.nostd-host-bare-reset",
            "no_std bare host probe reset",
            NOSTD_HOST_BARE_OUT,
        ),
        Step::command(
            "isolation.nostd-host-bare-build",
            "no_std bare host end-to-end build",
            "cargo",
            vec![
                "run",
                "-p",
                "acacia-dev",
                "--",
                "nostd-host-probe",
                "bare",
                "--out",
                NOSTD_HOST_BARE_OUT,
            ],
        )
        .with_artifact_evidence()
        .producing_workspace_artifact(NOSTD_HOST_BARE_RECEIPT)
        .producing_workspace_artifact(NOSTD_HOST_BARE_STATICLIB)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(1_800)),
        Step::command(
            "isolation.nostd-host-bare-tripwire",
            "no_std bare host staticlib symbol tripwire",
            "grep",
            vec!["-q", "-a", "acacia_host_init", NOSTD_HOST_BARE_STATICLIB],
        )
        .with_artifact_evidence()
        .requiring_workspace_artifact(NOSTD_HOST_BARE_STATICLIB)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(30)),
        Step::command(
            "isolation.runtime-render3d-build",
            "runtime render3d-without-animation link",
            "cargo",
            vec![
                "build",
                "-p",
                "acacia-runtime",
                "--no-default-features",
                "--features",
                "acacia-rendering3d",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .with_timeout(Duration::from_secs(600)),
    ];
    steps
        .into_iter()
        .map(|step| {
            if step.id.as_str().starts_with("isolation.runtime-wasm-") {
                step.using_exclusive_resource(StepResource::RuntimeWasm)
            } else if step.id.as_str().starts_with("isolation.nostd-host-") {
                step.with_env("CARGO_BUILD_JOBS", "4")
                    .using_exclusive_resource(StepResource::NoStdHost)
            } else {
                step
            }
        })
        .collect()
}

fn import_cli_default_negative_test_step() -> Step {
    const TEST: &str =
        "import_model::tests::stage_external_model_rejects_unsupported_extension";
    libtest_step(
        "isolation.import-cli-default-negative-test",
        "import CLI default-feature unsupported-format negative test",
        vec![
            "test",
            "-p",
            "acacia-import-cli",
            "--lib",
            TEST,
            "--",
            "--exact",
        ],
        LibtestSelection::new(Some(TEST), true, false),
        vec![
            LibtestSuite::new("acacia-import-cli", CargoTestTarget::Lib)
                ,
        ],
    )
    .with_timeout(Duration::from_secs(180))
}

// Every wasm32 step passes this directory so an ambient `CARGO_TARGET_DIR`
// cannot route the cdylib somewhere the workspace-relative reset and tripwire
// steps never look -- there the `rm -f` would pass vacuously and the tripwire
// would grep bytes no build in this run produced. The checks share the builds'
// directory on purpose, so they reuse its dependency artifacts.
const RUNTIME_WASM32_TARGET_DIR: &str = "target/acacia-dev/runtime-wasm32";

const RUNTIME_WASM32_CDYLIB: &str =
    "target/acacia-dev/runtime-wasm32/wasm32-unknown-unknown/debug/acacia_runtime.wasm";

const NOSTD_HOST_DESKTOP_OUT: &str = "target/acacia-dev/nostd-host/desktop";
const NOSTD_HOST_DESKTOP_RECEIPT: &str =
    "target/acacia-dev/nostd-host/desktop/receipt.txt";
const NOSTD_HOST_BARE_OUT: &str = "target/acacia-dev/nostd-host/bare";
const NOSTD_HOST_BARE_RECEIPT: &str = "target/acacia-dev/nostd-host/bare/receipt.txt";
const NOSTD_HOST_BARE_STATICLIB: &str =
    "target/acacia-dev/nostd-host/bare/staged/libacacia_host.a";

fn nostd_host_reset_step(id: &'static str, name: &'static str, out: &'static str) -> Step {
    Step::command(id, name, "rm", vec!["-rf", out])
        .no_cache()
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(30))
}

fn nostd_host_receipt_tripwire_step(
    id: &'static str,
    name: &'static str,
    receipt: &'static str,
) -> Step {
    Step::command(id, name, "grep", vec!["-q", "^status=ok$", receipt])
        .with_artifact_evidence()
        .requiring_workspace_artifact(receipt)
        .requiring_host(HostPlatform::UnixDesktop)
        .with_timeout(Duration::from_secs(30))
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

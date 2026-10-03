use std::time::Duration;

use super::{libtest_step, node_featureless_test_step};
use crate::cargo_target::CargoTestTarget;
use crate::verify::{EvidencePolicy, HostPlatform, LibtestSelection, LibtestSuite, Step};

pub(super) fn compile_steps() -> Vec<Step> {
    vec![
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
    ]
}

pub(super) fn runtime_render3d_link_step() -> Step {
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
    .with_timeout(Duration::from_secs(600))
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

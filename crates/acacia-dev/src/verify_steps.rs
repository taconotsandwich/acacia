use std::time::Duration;

use super::{HostPlatform, Step, UiPlatform};

pub(crate) fn headless_validation_steps() -> Vec<Step> {
    let mut steps = fast_steps();
    steps.extend(editor_steps());
    steps.extend(replay_steps());
    steps.extend(ui_doc_steps());
    steps.extend(input_steps());
    steps.extend(viewport_steps());
    steps.extend(tilemap_steps());
    steps.extend(physics_steps());
    steps.extend(coreclr_steps());
    steps.extend(gpu_steps());
    steps.extend(dogfood_steps());
    steps.extend(dogfood_runtime_steps());
    steps.extend(feature_isolation_steps());
    dedup_steps(steps)
}

pub(crate) fn all_steps() -> Vec<Step> {
    let mut steps = headless_validation_steps();
    steps.extend(ui_linux_steps());
    steps.extend(ui_mac_steps());
    steps.extend(release_steps());
    steps.extend(build_matrix_steps());
    steps.extend(device_smoke_steps());
    dedup_steps(steps)
}

pub(crate) fn mac_steps() -> Vec<Step> {
    let mut steps = headless_validation_steps();
    steps.extend(ui_mac_steps());
    dedup_steps(steps)
}

pub(crate) fn linux_steps() -> Vec<Step> {
    let mut steps = headless_validation_steps();
    steps.extend(ui_linux_steps());
    dedup_steps(steps)
}

pub(crate) fn android_steps() -> Vec<Step> {
    headless_validation_steps()
}

pub(crate) fn fast_steps() -> Vec<Step> {
    vec![
        Step::command("rustfmt check", "cargo", vec!["fmt", "--check"])
            .with_timeout(Duration::from_secs(120)),
        Step::command(
            "editor baseline clippy",
            "cargo",
            vec![
                "clippy",
                "--no-deps",
                "-p",
                "acacia-dev",
                "-p",
                "acacia-cli",
                "-p",
                "acacia-editor",
                "-p",
                "acacia-editor-runtime",
                "-p",
                "acacia-editor-mcp",
                "--all-targets",
            ],
        )
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "dev runner unit tests",
            "cargo",
            vec!["test", "-p", "acacia-dev"],
        )
        .with_timeout(Duration::from_secs(90)),
        Step::command(
            "editor crate unit and integration tests",
            "cargo",
            vec!["test", "-p", "acacia-editor"],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "editor runtime ordinary tests",
            "cargo",
            vec!["test", "-p", "acacia-editor-runtime"],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "editor shell unit tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--bin",
                "acacia-editor-shell",
                "--",
                "--test-threads=1",
            ],
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "editor CLI session tests",
            "cargo",
            vec!["test", "-p", "acacia-cli", "editor::"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "MCP protocol tests",
            "cargo",
            vec!["test", "-p", "acacia-editor-mcp"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "C# Engine tests",
            "dotnet",
            vec![
                "test",
                "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
                "--nologo",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "C# Engine browser network contract tests",
            "dotnet",
            vec![
                "test",
                "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
                "--nologo",
                "--artifacts-path",
                "target/acacia-dev/managed-browser-network-contract",
                "--filter",
                "FullyQualifiedName~ManagedNetworkImports_KeepWorldAndNativeLibrariesSeparated|FullyQualifiedName~Browser_",
                "-p:AcaciaBrowser=true",
                "-p:AcaciaSkipNativeBuild=true",
                "-p:SkipCargoBuildForTests=true",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "C# Engine input-only package build",
            "dotnet",
            vec![
                "build",
                "dotnet/Acacia/Engine/Acacia.Engine.csproj",
                "--nologo",
                "--artifacts-path",
                "target/acacia-dev/managed-package-window-absent",
                "-p:AcaciaEnginePackageDefines=ACACIA_ENGINE_PACKAGE_ACACIA_CORE%3BACACIA_ENGINE_PACKAGE_ACACIA_INPUT",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "C# Engine render-only package build",
            "dotnet",
            vec![
                "build",
                "dotnet/Acacia/Engine/Acacia.Engine.csproj",
                "--nologo",
                "--artifacts-path",
                "target/acacia-dev/managed-package-render-only",
                "-p:AcaciaEnginePackageDefines=ACACIA_ENGINE_PACKAGE_ACACIA_CORE%3BACACIA_ENGINE_PACKAGE_ACACIA_RENDER",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "C# Engine window package build",
            "dotnet",
            vec![
                "build",
                "dotnet/Acacia/Engine/Acacia.Engine.csproj",
                "--nologo",
                "--artifacts-path",
                "target/acacia-dev/managed-package-window-present",
                "-p:AcaciaEnginePackageDefines=ACACIA_ENGINE_PACKAGE_ACACIA_CORE%3BACACIA_ENGINE_PACKAGE_ACACIA_INPUT%3BACACIA_ENGINE_PACKAGE_ACACIA_RENDER%3BACACIA_ENGINE_PACKAGE_ACACIA_WINDOW",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "C# Engine package surface verification",
            "dotnet",
            vec![
                "run",
                "--project",
                "dotnet/Acacia/Engine/PackageSurfaceVerifier/PackageSurfaceVerifier.csproj",
                "--",
                "target/acacia-dev/managed-package-window-absent/bin/Acacia.Engine/debug/Acacia.Engine.dll",
                "target/acacia-dev/managed-package-render-only/bin/Acacia.Engine/debug/Acacia.Engine.dll",
                "target/acacia-dev/managed-package-window-present/bin/Acacia.Engine/debug/Acacia.Engine.dll",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "C# Editor tests",
            "dotnet",
            vec![
                "test",
                "dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj",
                "--nologo",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "C# Weaver tests",
            "dotnet",
            vec![
                "test",
                "dotnet/Acacia/Weaver/Tests/WeaverTests.csproj",
                "--nologo",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "generated FFI binding consistency",
            "cargo",
            vec!["run", "-p", "acacia-dev", "--", "check-bindgen"],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "engine package catalog consistency",
            "cargo",
            vec![
                "run",
                "-p",
                "acacia-dev",
                "--",
                "engine-package-sync",
                "--check",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
    ]
}

pub(crate) fn editor_steps() -> Vec<Step> {
    vec![
        Step::command(
            "editor workflow tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "--test", "workflows"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor UX snapshot tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "--test", "ux_snapshots"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor CLI session tests",
            "cargo",
            vec!["test", "-p", "acacia-cli", "editor::"],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

pub(crate) fn replay_steps() -> Vec<Step> {
    vec![
        Step::command(
            "editor protocol replay unit tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "protocol::tests::"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor route schema contract tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "route_descriptor_contract"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor route inventory and replay UX snapshot",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor",
                "--test",
                "ux_snapshots",
                "route_schema_and_session_replay",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor CLI replay tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-cli",
                "editor::session_log_records_replayable_requests_and_responses",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

pub(crate) fn ui_doc_steps() -> Vec<Step> {
    vec![Step::command(
        "UI document style and linked CSS UX snapshot",
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor",
            "--test",
            "ux_snapshots",
            "ui_document_style",
        ],
    )
    .with_timeout(Duration::from_secs(180))]
}

pub(crate) fn input_steps() -> Vec<Step> {
    vec![
        Step::command(
            "editor input route UX snapshot",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor",
                "--test",
                "ux_snapshots",
                "input_route",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        coreclr_no_run_step("CoreCLR input injection compile", "input_injection"),
    ]
}

pub(crate) fn viewport_steps() -> Vec<Step> {
    vec![
        Step::command(
            "UI canvas viewport pointer mapping",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-ui",
                "scaled_overlay_pointer_maps_viewport_position_to_canvas_layout",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor shell viewport reload model",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "reload_world_does_not_accumulate_entities",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor shell viewport command surface",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "execute_command_runs_builtins_on_preview_world",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

pub(crate) fn tilemap_steps() -> Vec<Step> {
    vec![
        Step::command(
            "tilemap visible range tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "visible_range"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "tilemap frame prep tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "frame_prep"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "tilemap isometric picking tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "isometric_cell_from_local_picks_the_containing_diamond",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "tilemap end-to-end viewport tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "--test", "end_to_end"],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "tilemap collision integration tests",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-tilemap",
                "--test",
                "collision_integration",
                "--features",
                "physics-2d",
            ],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "tilemap shader parse tests",
            "cargo",
            vec!["test", "-p", "acacia-tilemap", "--test", "shader_parse"],
        )
        .with_timeout(Duration::from_secs(180)),
    ]
}

pub(crate) fn physics_steps() -> Vec<Step> {
    vec![
        Step::command(
            "physics 3D API tests",
            "cargo",
            vec!["test", "-p", "acacia-physics3d"],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "physics 2D API tests",
            "cargo",
            vec!["test", "-p", "acacia-physics2d"],
        )
        .with_timeout(Duration::from_secs(240)),
        Step::command(
            "physics 3D rapier backend phase-gate tests",
            "cargo",
            vec!["test", "-p", "acacia-physics3d-rapier"],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "physics 2D rapier backend phase-gate tests",
            "cargo",
            vec!["test", "-p", "acacia-physics2d-rapier"],
        )
        .with_timeout(Duration::from_secs(300)),
    ]
}

pub(crate) fn coreclr_steps() -> Vec<Step> {
    let mut steps = coreclr_no_run_steps();
    steps.extend([
        isolated_coreclr_step(
            "CoreCLR scripted play",
            "scripted_play",
            "coreclr_script_executes_and_mutates_transform",
        ),
        isolated_coreclr_step(
            "CoreCLR input injection",
            "input_injection",
            "injected_keys_reach_a_script_via_the_keyboard_api",
        ),
    ]);
    steps
}

pub(crate) fn coreclr_no_run_steps() -> Vec<Step> {
    vec![
        coreclr_no_run_step("CoreCLR scripted play compile", "scripted_play"),
        coreclr_no_run_step("CoreCLR input injection compile", "input_injection"),
    ]
}

pub(crate) fn coreclr_no_run_step(name: &'static str, test_file: &'static str) -> Step {
    Step::command(
        name,
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            test_file,
            "--no-run",
        ],
    )
    .with_timeout(Duration::from_secs(180))
}

pub(crate) fn isolated_coreclr_step(
    name: &'static str,
    test_file: &'static str,
    test_name: &'static str,
) -> Step {
    Step::command(
        name,
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            test_file,
            test_name,
            "--",
            "--ignored",
            "--exact",
            "--test-threads=1",
        ],
    )
    .with_env("RUST_TEST_THREADS", "1")
    .with_env("ACACIA_VERIFY_STRICT_CORECLR", "1")
    .with_timeout(Duration::from_secs(300))
}

pub(crate) fn gpu_steps() -> Vec<Step> {
    let mut steps = gpu_runtime_steps();
    steps.extend(gpu_readback_steps());
    steps.extend(gpu_shell_steps());
    steps
}

pub(crate) fn gpu_runtime_steps() -> Vec<Step> {
    vec![Step::command(
        "runtime offscreen render tests",
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-runtime",
            "--test",
            "render_frame",
            "--",
            "--ignored",
        ],
    )
    .with_timeout(Duration::from_secs(240))]
}

pub(crate) fn gpu_readback_steps() -> Vec<Step> {
    vec![Step::command(
        "GPU readback tests",
        "cargo",
        vec!["test", "-p", "acacia-gpu", "--test", "texture_readback"],
    )
    .with_timeout(Duration::from_secs(180))]
}

pub(crate) fn gpu_shell_steps() -> Vec<Step> {
    vec![Step::command(
        "shell viewport model tests",
        "cargo",
        vec![
            "test",
            "-p",
            "acacia-editor-shell",
            "--test",
            "viewport_render",
        ],
    )
    .with_timeout(Duration::from_secs(240))]
}

pub(crate) fn ui_linux_steps() -> Vec<Step> {
    vec![
        Step::ui(
            "Linux KDE GUI preflight",
            UiPlatform::LinuxKde,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-dev",
                "tests::linux_ui_preflight",
                "--",
                "--ignored",
                "--exact",
            ],
        )
        .with_timeout(Duration::from_secs(60)),
        Step::ui(
            "Linux KDE viewport render readback",
            UiPlatform::LinuxKde,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "reload_world_preserves_editor_camera",
                "--",
                "--exact",
                "--test-threads=1",
            ],
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240)),
        Step::ui(
            "Linux KDE viewport resize readback",
            UiPlatform::LinuxKde,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "resize_changes_readback_dimensions",
                "--",
                "--exact",
                "--test-threads=1",
            ],
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240)),
    ]
}

pub(crate) fn ui_mac_steps() -> Vec<Step> {
    vec![
        Step::ui(
            "macOS GUI preflight",
            UiPlatform::MacOs,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-dev",
                "tests::mac_ui_preflight",
                "--",
                "--ignored",
                "--exact",
            ],
        )
        .with_timeout(Duration::from_secs(60)),
        Step::ui(
            "macOS native editor window automation",
            UiPlatform::MacOs,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-dev",
                "tests::mac_ui_native_editor_smoke",
                "--",
                "--ignored",
                "--exact",
                "--test-threads=1",
            ],
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(900)),
        Step::ui(
            "macOS viewport render readback",
            UiPlatform::MacOs,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "reload_world_preserves_editor_camera",
                "--",
                "--exact",
                "--test-threads=1",
            ],
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240)),
        Step::ui(
            "macOS viewport resize readback",
            UiPlatform::MacOs,
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-editor-shell",
                "--test",
                "viewport_render",
                "resize_changes_readback_dimensions",
                "--",
                "--exact",
                "--test-threads=1",
            ],
        )
        .with_env("RUST_TEST_THREADS", "1")
        .with_timeout(Duration::from_secs(240)),
    ]
}

pub(crate) fn dogfood_steps() -> Vec<Step> {
    vec![Step::command(
        "backend client/server conformance",
        "cargo",
        vec![
            "test",
            "--locked",
            "-p",
            "acacia-dev",
            "--test",
            "backend_conformance",
            "backend_conformance",
            "--",
            "--ignored",
            "--exact",
            "--test-threads=1",
            "--nocapture",
        ],
    )
    .requiring_host(HostPlatform::LinuxX86_64)
    .with_env("CARGO_BUILD_JOBS", "2")
    .with_env("RUST_TEST_THREADS", "1")
    .with_timeout(Duration::from_secs(1_800))]
}

pub(crate) fn dogfood_runtime_steps() -> Vec<Step> {
    vec![
        coreclr_no_run_step("CoreCLR runtime API probe compile", "runtime_api_probe"),
        isolated_coreclr_step(
            "CoreCLR runtime API probe",
            "runtime_api_probe",
            "runtime_window_input_and_asset_server_apis",
        ),
    ]
}

pub(crate) fn feature_isolation_steps() -> Vec<Step> {
    vec![
        Step::command(
            "node scripting-off tests",
            "cargo",
            vec!["test", "-p", "acacia-node", "--no-default-features"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "vfx no-default-features build",
            "cargo",
            vec!["build", "-p", "acacia-vfx", "--no-default-features"],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "terrain no-default-features build",
            "cargo",
            vec!["build", "-p", "acacia-terrain", "--no-default-features"],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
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
        .with_timeout(Duration::from_secs(300)),
        Step::command(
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
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "gltf no-default-features build",
            "cargo",
            vec!["build", "-p", "acacia-gltf", "--no-default-features"],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "fbx no-default-features build",
            "cargo",
            vec!["build", "-p", "acacia-fbx", "--no-default-features"],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "obj no-default-features build",
            "cargo",
            vec!["build", "-p", "acacia-obj", "--no-default-features"],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "runtime no-default-features build",
            "cargo",
            vec!["build", "-p", "acacia-runtime", "--no-default-features"],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "tween FFI test compile",
            "cargo",
            vec![
                "test",
                "-p",
                "acacia-tween",
                "--test",
                "ffi_tests",
                "--no-run",
            ],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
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
        .with_timeout(Duration::from_secs(300)),
        Step::command(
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
        .with_timeout(Duration::from_secs(300)),
        Step::command(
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
        .with_timeout(Duration::from_secs(300)),
        Step::command(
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
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "editor-runtime render-only check",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia-editor-runtime",
                "--no-default-features",
                "--features",
                "editor-package-acacia-editor,editor-package-acacia-render",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "editor-shell render-only check",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia-editor-shell",
                "--no-default-features",
                "--features",
                "editor-package-acacia-editor,editor-package-acacia-render",
            ],
        )
        .with_timeout(Duration::from_secs(300)),
        Step::command(
            "runtime wasm32 featureless check",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia-runtime",
                "--no-default-features",
                "--target",
                "wasm32-unknown-unknown",
            ],
        )
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "runtime wasm32 render-neutral check",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia-runtime",
                "--target",
                "wasm32-unknown-unknown",
                "--features",
                "acacia-window",
            ],
        )
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "runtime wasm32 combined render check",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia-runtime",
                "--target",
                "wasm32-unknown-unknown",
                "--features",
                "acacia-render2d,acacia-render3d,acacia-window",
            ],
        )
        .with_timeout(Duration::from_secs(600)),
        // Full builds (not `--lib`): besides producing the cdylib the tripwire
        // greps, they link the wasm32 `[[bin]]` stub, which guards the
        // `--export-dynamic` keying in acacia-runtime/build.rs's `main` -- a
        // host-cfg regression there hands rust-lld's wasm flavor a GNU-ld flag
        // and fails exactly this link. Two limits of that guard: it only
        // triggers when verify itself runs on a Linux host (elsewhere the
        // regressed host cfg is false either way), and it never reaches
        // `link_static_native_plugins` in the same file, which early-returns
        // unless ACACIA_PLUGIN_STATICLIBS is set (only acacia-build's release
        // static-plugin path sets it). Each build is preceded by an artifact
        // reset so its tripwire cannot pass against stale bytes from an
        // earlier build under `--keep-going`.
        runtime_wasm32_artifact_reset_step("runtime wasm32 web-entry artifact reset"),
        Step::command(
            "runtime wasm32 web-entry build",
            "cargo",
            vec![
                "build",
                "-p",
                "acacia-runtime",
                "--target",
                "wasm32-unknown-unknown",
                "--features",
                "acacia-render2d,acacia-window",
            ],
        )
        .with_timeout(Duration::from_secs(600)),
        runtime_wasm32_export_tripwire_step("runtime wasm32 web-entry export tripwire"),
        runtime_wasm32_artifact_reset_step("runtime wasm32 scaffold web artifact reset"),
        Step::command(
            "runtime wasm32 scaffold web build",
            "cargo",
            vec![
                "build",
                "-p",
                "acacia-runtime",
                "--target",
                "wasm32-unknown-unknown",
                "--features",
                "acacia-render3d,acacia-window",
            ],
        )
        .with_timeout(Duration::from_secs(600)),
        runtime_wasm32_export_tripwire_step("runtime wasm32 scaffold web export tripwire"),
        Step::command(
            "runtime render3d-without-animation link",
            "cargo",
            vec![
                "build",
                "-p",
                "acacia-runtime",
                "--no-default-features",
                "--features",
                "acacia-render3d",
            ],
        )
        .with_timeout(Duration::from_secs(600)),
    ]
}

const RUNTIME_WASM32_CDYLIB: &str = "target/wasm32-unknown-unknown/debug/acacia_runtime.wasm";

// Both wasm32 web builds write the same artifact path with different feature
// sets, and a build that fails before relinking would otherwise leave the
// previous build's bytes for the paired tripwire to grep. Deleting the
// artifact first makes each tripwire attest its own build: after a failed
// build the file is absent and `grep` exits nonzero (missing file), so the
// tripwire fails loudly even under `--keep-going`.
fn runtime_wasm32_artifact_reset_step(name: &'static str) -> Step {
    Step::command(name, "rm", vec!["-f", RUNTIME_WASM32_CDYLIB])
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
fn runtime_wasm32_export_tripwire_step(name: &'static str) -> Step {
    Step::command(
        name,
        "grep",
        vec!["-q", "-a", "acacia_runtime_run_web", RUNTIME_WASM32_CDYLIB],
    )
    .with_timeout(Duration::from_secs(30))
}

pub(crate) fn release_steps() -> Vec<Step> {
    vec![
        Step::command(
            "build target and profile contract tests",
            "cargo",
            vec!["test", "-p", "acacia-cli", "platform::"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "desktop bundle contract tests",
            "cargo",
            vec!["test", "-p", "acacia-cli", "bundle::test_bundle_"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "editor build route streaming tests",
            "cargo",
            vec!["test", "-p", "acacia-editor", "run_streaming_command"],
        )
        .with_timeout(Duration::from_secs(180)),
        Step::command(
            "release minimal CLI build",
            "cargo",
            vec![
                "build",
                "-p",
                "acacia-cli",
                "--release",
                "--no-default-features",
            ],
        )
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "release full CLI build",
            "cargo",
            vec![
                "build",
                "-p",
                "acacia-cli",
                "--release",
                "--no-default-features",
                "--features",
                "full",
            ],
        )
        .with_timeout(Duration::from_secs(600)),
        Step::command(
            "release editor shell build",
            "cargo",
            vec!["build", "-p", "acacia-editor-shell", "--release"],
        )
        .with_timeout(Duration::from_secs(600)),
    ]
}

pub(crate) fn build_matrix_steps() -> Vec<Step> {
    Vec::new()
}

pub(crate) fn device_smoke_steps() -> Vec<Step> {
    Vec::new()
}

pub(crate) fn dedup_steps(steps: Vec<Step>) -> Vec<Step> {
    let mut unique = Vec::new();
    for step in steps {
        if !unique.iter().any(|seen| seen == &step) {
            unique.push(step);
        }
    }
    unique
}

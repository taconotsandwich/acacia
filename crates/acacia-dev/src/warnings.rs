use std::path::Path;

use crate::{run_status, workspace_root};

/// Packages that can be linted on every supported runtime/game host without
/// pulling an editor product into their dependency graph.
pub(crate) const RUNTIME_PACKAGES: &[&str] = &[
    "acacia",
    "acacia-acceptance-native-script-probe",
    "acacia-animation2d",
    "acacia-animation3d",
    "acacia-api-desc",
    "acacia-api-manifest",
    "acacia-app",
    "acacia-aseprite",
    "acacia-asset",
    "acacia-audio",
    "acacia-behavior",
    "acacia-benchmark-support",
    "acacia-binary",
    "acacia-bindgen",
    "acacia-boot",
    "acacia-boot-linkcheck",
    "acacia-build",
    "acacia-cli",
    "acacia-cloth",
    "acacia-collections",
    "acacia-console",
    "acacia-core",
    "acacia-derive",
    "acacia-dev-bundle",
    "acacia-dylib",
    "acacia-ecs",
    "acacia-fs",
    "acacia-editor-manifest",
    "acacia-editor-play",
    "acacia-editor-protocol",
    "acacia-editor-test-support",
    "acacia-engine-identity",
    "acacia-engine-packages",
    "acacia-fbx",
    "acacia-gizmos",
    "acacia-gltf",
    "acacia-gpu",
    "acacia-gpu-test-support",
    "acacia-graph",
    "acacia-graph-view",
    "acacia-graph-view-build",
    "acacia-graph-view-ui",
    "acacia-http",
    "acacia-http-cdylib",
    "acacia-image",
    "acacia-import",
    "acacia-import-cli",
    "acacia-import-protocol",
    "acacia-import-support",
    "acacia-import-test-support",
    "acacia-input",
    "acacia-input-core",
    "acacia-light2d",
    "acacia-light3d",
    "acacia-line",
    "acacia-loader",
    "acacia-material",
    "acacia-mesh",
    "acacia-model-import",
    "acacia-navigation-core",
    "acacia-navigation2d",
    "acacia-navigation3d",
    "acacia-net",
    "acacia-net-cdylib",
    "acacia-net-derive",
    "acacia-node",
    "acacia-obj",
    "acacia-paths",
    "acacia-physics2d",
    "acacia-physics2d-rapier",
    "acacia-physics3d",
    "acacia-physics3d-rapier",
    "acacia-pkg",
    "acacia-post",
    "acacia-process-supervisor",
    "acacia-profiler",
    "acacia-project",
    "acacia-reflect",
    "acacia-render",
    "acacia-render2d",
    "acacia-render3d",
    "acacia-rhi",
    "acacia-rhi-ash",
    "acacia-rhi-metal",
    "acacia-rhi-wgpu",
    "acacia-run",
    "acacia-runtime",
    "acacia-runtime-cdylib",
    "acacia-script-cs",
    "acacia-script-manifest",
    "acacia-script-rs",
    "acacia-script-rs-derive",
    "acacia-scripting-build",
    "acacia-scripting-core",
    "acacia-scripting-ffi",
    "acacia-shader",
    "acacia-shader-aot",
    "acacia-storage",
    "acacia-terrain",
    "acacia-terrain-import",
    "acacia-test",
    "acacia-test-derive",
    "acacia-test-host",
    "acacia-test-runner",
    "acacia-tilemap",
    "acacia-tween",
    "acacia-ufbx",
    "acacia-ui",
    "acacia-ui-api",
    "acacia-ui-compiler",
    "acacia-ui-controls",
    "acacia-ui-core",
    "acacia-ui-layout",
    "acacia-ui-paint",
    "acacia-ui-style",
    "acacia-ui-text",
    "acacia-validation",
    "acacia-vfx",
    "acacia-video",
    "acacia-video-ffmpeg",
    "acacia-video-fixtures",
    "acacia-video-videotoolbox",
    "acacia-video-vulkan",
    "acacia-wgsl-minify",
    "acacia-window",
    "acacia-winit",
    "acacia-world-hydrate",
];

/// Editor products and workspace packages whose all-targets build reaches one.
pub(crate) const EDITOR_PACKAGES: &[&str] = &[
    "acacia-acceptance",
    "acacia-dev",
    "acacia-editor",
    "acacia-editor-cdylib",
    "acacia-editor-cli",
    "acacia-editor-host",
    "acacia-editor-mcp",
    "acacia-editor-runtime",
    "acacia-editor-shell",
    "acacia-editor-theme",
    "acacia-launcher",
    "acacia-play-child",
];

/// The package-qualified features that a `required-features` Cargo target needs
/// before `--all-targets` will build it. Cargo drops such a target from the
/// selection in silence when its features are off, and this ratchet is the only
/// command that compiles every target of every workspace package, so a gated
/// target it skipped compiled nowhere at all: the sweep stayed green while the
/// target rotted. Feature unification across a many-package selection did light
/// most of them up by accident, but an accident is not a guarantee — it moves
/// with any default-feature edit, and what it missed no routine check ever
/// built. Declaring the features keeps the guarantee, and it also compiles the
/// `#[cfg(feature)]` code those features unlock inside targets the sweep already
/// had. The two lists are the projection of live Cargo metadata, split so each
/// qualified package is one its own run selects; they are pinned against
/// `cargo metadata` by
/// `gated_target_features_project_every_required_features_target`.
const RUNTIME_GATED_TARGET_FEATURES: &[&str] = &[
    "acacia-animation2d/render",
    "acacia-audio/dimension-2d",
    "acacia-audio/dimension-3d",
    "acacia-audio/ffi",
    "acacia-boot-linkcheck/bare",
    "acacia-boot-linkcheck/desktop",
    "acacia-cloth/ffi",
    "acacia-dylib/loader",
    "acacia-ecs/dimension-2d",
    "acacia-ecs/dimension-3d",
    "acacia-import/acacia-animation3d",
    "acacia-import/acacia-graph",
    "acacia-import/acacia-import-fbx",
    "acacia-import/acacia-import-gltf",
    "acacia-import/acacia-rendering",
    "acacia-import/acacia-rendering2d",
    "acacia-import/import-worker",
    "acacia-import/import-worker-fixtures",
    "acacia-input/authoring",
    "acacia-light2d/shader-authoring",
    "acacia-light3d/shader-authoring",
    "acacia-line/ffi",
    "acacia-line/shader-authoring",
    "acacia-loader/authoring",
    "acacia-loader/std",
    "acacia-material/shader-authoring",
    "acacia-model-import/animation",
    "acacia-model-import/mesh",
    "acacia-navigation-core/ffi",
    "acacia-navigation2d/ffi",
    "acacia-net/authority",
    "acacia-net/insecure-skip-verify",
    "acacia-net/replication",
    "acacia-node/authoring",
    "acacia-node/dimension-2d",
    "acacia-node/scripting",
    "acacia-node/std",
    "acacia-physics2d/ffi",
    "acacia-physics3d/ffi",
    "acacia-post/post3d",
    "acacia-post/shader-authoring",
    "acacia-render/shader-authoring",
    "acacia-render2d/ffi",
    "acacia-render2d/lighting-2d",
    "acacia-render2d/render",
    "acacia-render2d/shader-authoring",
    "acacia-render3d/shader-authoring",
    "acacia-script-rs/plugin",
    "acacia-script-rs/std",
    "acacia-scripting-core/dimension-2d",
    "acacia-scripting-core/dimension-3d",
    "acacia-scripting-core/managed",
    "acacia-shader/authoring",
    "acacia-shader/compute",
    "acacia-shader/graph-authoring",
    "acacia-terrain/authoring",
    "acacia-terrain/ffi",
    "acacia-terrain/physics-3d",
    "acacia-terrain/runtime-render",
    "acacia-terrain/shader-authoring",
    "acacia-terrain/source",
    "acacia-test-runner/build",
    "acacia-tilemap/ffi",
    "acacia-tilemap/physics-2d",
    "acacia-tilemap/render",
    "acacia-tilemap/shader-authoring",
    "acacia-tween/dimension-3d",
    "acacia-tween/ffi",
    "acacia-tween/profiler",
    "acacia-ui-paint/shader-authoring",
    "acacia-video-fixtures/generator",
    "acacia/acacia-audio",
    "acacia/acacia-input",
    "acacia/acacia-physics2d",
    "acacia/acacia-physics3d",
    "acacia/acacia-rendering3d",
];

/// Run C's half of the gated-target projection.
const EDITOR_GATED_TARGET_FEATURES: &[&str] = &[
    "acacia-editor-runtime/editor-package-acacia-rendering",
    "acacia-editor-runtime/editor-package-acacia-video",
    "acacia-editor-shell/editor-package-acacia-editor",
    "acacia-editor-shell/editor-package-acacia-rendering",
    "acacia-editor-shell/editor-package-acacia-rendering2d",
    "acacia-editor-shell/editor-package-acacia-rendering3d",
    "acacia-editor-shell/editor-package-acacia-ui",
    "acacia-editor/editor-package-acacia-animation3d",
    "acacia-editor/editor-package-acacia-navigation3d",
    "acacia-editor/editor-package-acacia-rendering3d",
    "acacia-editor/editor-package-acacia-timeline",
    "acacia-editor/editor-package-acacia-ui",
    "acacia-editor/import-worker-fixtures",
    "acacia-play-child/play-backend",
];

pub(crate) fn warnings(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just check warnings".to_string());
    }
    let root = workspace_root()?;

    println!();
    println!("==> Run A: clippy on clean runtime/game packages");
    run_clippy(
        &root,
        "run A (clean runtime/game packages)",
        &runtime_clean_clippy_args(),
    )?;

    if cfg!(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        )
    )) {
        println!();
        println!("==> Run C: clippy on editor products and their workspace consumers");
        run_clippy(&root, "run C (editor packages)", &editor_clippy_args())?;
    }

    println!();
    println!("workspace warnings ratchet: no warnings in the packages supported by this host");
    Ok(())
}

/// Run A: deny warnings in every runtime/game package, with no exceptions.
pub(crate) fn runtime_clean_clippy_args() -> Vec<&'static str> {
    clippy_args(
        RUNTIME_PACKAGES.iter().copied(),
        RUNTIME_GATED_TARGET_FEATURES.iter().copied(),
    )
}

/// Run C: deny warnings in editor products and workspace packages whose
/// all-targets build reaches them. The verifier gates this command to Unix.
pub(crate) fn editor_clippy_args() -> Vec<&'static str> {
    clippy_args(
        EDITOR_PACKAGES.iter().copied(),
        EDITOR_GATED_TARGET_FEATURES.iter().copied(),
    )
}

fn clippy_args(
    packages: impl IntoIterator<Item = &'static str>,
    features: impl IntoIterator<Item = &'static str>,
) -> Vec<&'static str> {
    let mut args = vec!["clippy"];
    for package in packages {
        args.extend(["-p", package]);
    }
    args.extend(["--all-targets", "--locked"]);
    for feature in features {
        args.extend(["--features", feature]);
    }
    args.extend(["--", "-D", "warnings"]);
    args
}

fn run_clippy(root: &Path, label: &str, args: &[&str]) -> Result<(), String> {
    let owned_args = args.iter().map(ToString::to_string).collect::<Vec<_>>();
    run_status(root, "cargo", &owned_args)
        .map_err(|err| format!("workspace warnings ratchet {label}: {err}"))
}

#[cfg(test)]
#[path = "tests/warnings/mod.rs"]
mod tests;

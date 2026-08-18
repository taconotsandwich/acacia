use std::path::Path;

use crate::{run_status, workspace_root};

/// Packages that can be linted on every supported runtime/game host without
/// pulling an editor product into their dependency graph.
pub(crate) const RUNTIME_PACKAGES: &[&str] = &[
    "acacia",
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
    "acacia-editor-manifest",
    "acacia-editor-play",
    "acacia-editor-protocol",
    "acacia-editor-test-support",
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
    "acacia-image",
    "acacia-import",
    "acacia-import-cli",
    "acacia-import-protocol",
    "acacia-import-support",
    "acacia-import-test-support",
    "acacia-input",
    "acacia-input-core",
    "acacia-launcher",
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
    "acacia-script-cs",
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
    "acacia-tilemap",
    "acacia-tween",
    "acacia-ufbx",
    "acacia-ui",
    "acacia-ui-controls",
    "acacia-ui-core",
    "acacia-ui-layout",
    "acacia-ui-paint",
    "acacia-ui-style",
    "acacia-ui-text",
    "acacia-validation",
    "acacia-vfx",
    "acacia-video",
    "acacia-wgsl-minify",
    "acacia-window",
    "acacia-winit",
];

/// Editor products and workspace packages whose all-targets build reaches one.
pub(crate) const EDITOR_PACKAGES: &[&str] = &[
    "acacia-acceptance",
    "acacia-dev",
    "acacia-editor",
    "acacia-editor-cli",
    "acacia-editor-mcp",
    "acacia-editor-runtime",
    "acacia-editor-shell",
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
    "acacia-tilemap/ffi",
    "acacia-tilemap/physics-2d",
    "acacia-tilemap/render",
    "acacia-tilemap/shader-authoring",
    "acacia-tween/dimension-3d",
    "acacia-tween/ffi",
    "acacia-tween/profiler",
    "acacia-ui-paint/shader-authoring",
    "acacia/acacia-audio",
    "acacia/acacia-input",
    "acacia/acacia-physics2d",
    "acacia/acacia-physics3d",
    "acacia/acacia-rendering3d",
];

/// Run C's half of the gated-target projection.
const EDITOR_GATED_TARGET_FEATURES: &[&str] = &[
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
];

pub(crate) fn warnings(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just warnings".to_string());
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
mod tests {
    use std::collections::{BTreeSet, HashMap};

    use super::*;

    fn contains_pair(args: &[&str], first: &str, second: &str) -> bool {
        args.windows(2)
            .any(|pair| pair[0] == first && pair[1] == second)
    }

    fn selected_packages(args: &[&'static str]) -> BTreeSet<&'static str> {
        args.windows(2)
            .filter_map(|pair| (pair[0] == "-p").then_some(pair[1]))
            .collect()
    }

    #[test]
    fn warning_inventories_partition_the_workspace() {
        assert!(!RUNTIME_PACKAGES.is_empty());
        assert!(!EDITOR_PACKAGES.is_empty());

        let runtime = RUNTIME_PACKAGES.iter().copied().collect::<BTreeSet<_>>();
        let editor = EDITOR_PACKAGES.iter().copied().collect::<BTreeSet<_>>();
        assert!(
            runtime.is_disjoint(&editor),
            "runtime and editor warning inventories must not overlap"
        );

        let root = workspace_root().expect("workspace root should resolve");
        let metadata = cargo_metadata::MetadataCommand::new()
            .current_dir(root)
            .exec()
            .expect("cargo metadata should describe warning inventory");
        let workspace = metadata
            .packages
            .iter()
            .filter(|package| metadata.workspace_members.contains(&package.id))
            .map(|package| package.name.as_ref())
            .collect::<BTreeSet<_>>();
        let inventory = runtime.union(&editor).copied().collect::<BTreeSet<_>>();
        assert_eq!(
            inventory, workspace,
            "warning inventories must classify every workspace package exactly once"
        );

        let names = metadata
            .packages
            .iter()
            .map(|package| (package.id.clone(), package.name.as_ref()))
            .collect::<HashMap<_, _>>();
        let nodes = metadata
            .resolve
            .as_ref()
            .expect("cargo metadata should include a resolved graph")
            .nodes
            .iter()
            .map(|node| (node.id.clone(), node))
            .collect::<HashMap<_, _>>();
        for package in metadata
            .packages
            .iter()
            .filter(|package| runtime.contains(package.name.as_ref()))
        {
            let node = nodes
                .get(&package.id)
                .expect("workspace package should appear in the resolved graph");
            let editor_dependencies = node
                .deps
                .iter()
                .filter_map(|dependency| names.get(&dependency.pkg).copied())
                .filter(|dependency| editor.contains(dependency))
                .collect::<Vec<_>>();
            assert!(
                editor_dependencies.is_empty(),
                "runtime warning package {} reaches editor packages directly: {editor_dependencies:?}",
                package.name
            );
        }
    }

    #[test]
    fn runtime_run_selects_every_runtime_package() {
        let args = runtime_clean_clippy_args();
        let selected = selected_packages(&args);
        assert!(!args.contains(&"--workspace"));
        assert!(!args.contains(&"--exclude"));
        for package in RUNTIME_PACKAGES {
            assert!(
                selected.contains(package),
                "run A is missing runtime package {package}"
            );
        }
        for package in EDITOR_PACKAGES {
            assert!(
                !selected.contains(package),
                "run A must not compile editor package {package}"
            );
        }
        for feature in RUNTIME_GATED_TARGET_FEATURES {
            assert!(
                contains_pair(&args, "--features", feature),
                "run A is missing gated-target feature {feature}"
            );
        }
        assert!(args.contains(&"--all-targets"));
        assert!(args.contains(&"--locked"));
        assert!(contains_pair(&args, "-D", "warnings"));
    }

    #[test]
    fn editor_run_targets_every_editor_package_with_its_features() {
        let editor_args = editor_clippy_args();
        assert_eq!(
            selected_packages(&editor_args),
            EDITOR_PACKAGES.iter().copied().collect::<BTreeSet<_>>()
        );
        assert!(!editor_args.contains(&"--workspace"));
        assert!(!editor_args.contains(&"--exclude"));
        for feature in EDITOR_GATED_TARGET_FEATURES {
            assert!(
                contains_pair(&editor_args, "--features", feature),
                "run C is missing gated-target feature {feature}"
            );
        }
        assert!(contains_pair(&editor_args, "-D", "warnings"));
    }

    /// Every `required-features` Cargo target must be compiled by the ratchet
    /// run that selects its package. Cargo drops a gated target from an
    /// `--all-targets` selection without a word when its features are off, so a
    /// new gated target joins the workspace already invisible unless its
    /// features join the run with it — this is the pin that refuses.
    #[test]
    fn gated_target_features_project_every_required_features_target() {
        let root = workspace_root().expect("workspace root should resolve");
        let metadata = cargo_metadata::MetadataCommand::new()
            .current_dir(root)
            .no_deps()
            .exec()
            .expect("cargo metadata should describe the gated-target inventory");
        let mut expected = BTreeSet::new();
        for package in metadata
            .packages
            .iter()
            .filter(|package| metadata.workspace_members.contains(&package.id))
        {
            for target in &package.targets {
                for feature in &target.required_features {
                    expected.insert(format!("{}/{feature}", package.name));
                }
            }
        }

        let runs: [(&str, &[&str], Vec<&str>); 2] = [
            (
                "run A",
                RUNTIME_GATED_TARGET_FEATURES,
                RUNTIME_PACKAGES.to_vec(),
            ),
            (
                "run C",
                EDITOR_GATED_TARGET_FEATURES,
                EDITOR_PACKAGES.to_vec(),
            ),
        ];
        let mut declared = BTreeSet::new();
        for (label, features, packages) in &runs {
            let selected = packages.iter().copied().collect::<BTreeSet<_>>();
            for feature in *features {
                let (package, _) = feature.split_once('/').unwrap_or_else(|| {
                    panic!("{label} feature {feature} must be package-qualified")
                });
                assert!(
                    selected.contains(package),
                    "{label} enables {feature} but does not select {package}"
                );
                assert!(
                    declared.insert((*feature).to_owned()),
                    "{feature} is declared by more than one ratchet run"
                );
            }
        }

        assert_eq!(
            declared, expected,
            "the ratchet's gated-target features must be the exact Cargo metadata projection of \
             every `required-features` target; a target whose features are absent here is never \
             compiled by anything"
        );
    }
}

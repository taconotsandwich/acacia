//! acacia-gpu links one graphics backend per build, and its `wgpu` feature
//! swaps the portable wrapper in for the target's native one. Cargo turns a
//! feature on for every crate of a build that shares the dependency, so a
//! crate that needs wgpu on some targets must ask for it on those targets
//! alone. Asked for everywhere, it puts every Metal device of a macOS
//! workspace build on wgpu.

use std::{env, path::Path, process::Command};

use crate::workspace_root;

/// The tree line that shows acacia-gpu's backend switch turned on.
const WGPU: &str = "acacia-gpu feature \"wgpu\"";

/// Vulkan video borrows the renderer's Vulkan device.
const VULKAN_VIDEO: &str = "acacia-video-vulkan";

#[test]
fn vulkan_video_turns_wgpu_on_only_where_vulkan_decodes() {
    let root = workspace_root().expect("the tests run inside the workspace");

    // The control runs first: on Linux the decoder reaches the device through
    // wgpu's Vulkan interop, so its graph must show the feature, or this test
    // cannot see it in any graph.
    let linux = feature_tree(&root, VULKAN_VIDEO, "x86_64-unknown-linux-gnu");
    assert!(
        names(&linux, WGPU),
        "{VULKAN_VIDEO} reaches the Vulkan device through wgpu on Linux, so its graph must \
         show {WGPU}; reading it as absent means this test cannot see the feature:\n{linux}"
    );

    let macos = feature_tree(&root, VULKAN_VIDEO, "aarch64-apple-darwin");
    assert!(
        !names(&macos, WGPU),
        "{VULKAN_VIDEO} must not turn on {WGPU} for macOS: no Vulkan driver decodes video \
         there, and the feature would put every Metal device of the build on wgpu"
    );
}

/// The features one package's graph enables for `target`, one per line.
fn feature_tree(root: &Path, package: &str, target: &str) -> String {
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let output = Command::new(&cargo)
        .current_dir(root)
        .args(["tree", "-p", package, "--target", target])
        .args(["-e", "features", "--prefix", "none"])
        .output()
        .unwrap_or_else(|err| panic!("{cargo} tree -p {package} should run: {err}"));
    assert!(
        output.status.success(),
        "cargo tree -p {package} --target {target} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("cargo tree should print utf-8")
}

fn names(tree: &str, line: &str) -> bool {
    tree.lines().any(|candidate| candidate == line)
}

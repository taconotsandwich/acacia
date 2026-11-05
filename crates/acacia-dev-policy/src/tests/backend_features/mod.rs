//! acacia-gpu selects the native backend by default. Its `wgpu` feature
//! makes the portable wrapper the default instead. Cargo unifies features
//! across dependents, so a decoder asking for that feature changes the
//! renderer selection for the whole build.

use std::{env, path::Path, process::Command};

use acacia_dev_support::workspace_root;

/// The tree line that shows acacia-gpu's backend switch turned on.
const WGPU: &str = "acacia-gpu feature \"wgpu\"";

/// Vulkan video borrows the renderer's Vulkan device.
const VULKAN_VIDEO: &str = "acacia-video-vulkan";

#[test]
fn vulkan_video_leaves_acacia_gpu_on_the_native_backend() {
    let root = workspace_root().expect("the tests run inside the workspace");

    // The control runs first: the same graph with the feature asked for on the
    // command line must show it, or this test cannot see it in any graph.
    let forced = feature_tree(
        &root,
        VULKAN_VIDEO,
        "x86_64-unknown-linux-gnu",
        &["--features", "acacia-gpu/wgpu"],
    );
    assert!(
        enables_wgpu(&forced),
        "asking for {WGPU} on the command line must show it in the graph of \
         {VULKAN_VIDEO}; reading it as absent means this test cannot see the feature:\n{forced}"
    );

    assert!(
        links_wgpu(&forced),
        "the forced feature must link the portable backend"
    );

    for target in [
        "x86_64-unknown-linux-gnu",
        "x86_64-pc-windows-gnu",
        "aarch64-apple-darwin",
    ] {
        let tree = feature_tree(&root, VULKAN_VIDEO, target, &[]);
        assert!(
            !enables_wgpu(&tree),
            "{VULKAN_VIDEO} must not turn on {WGPU} for {target}: the decoder borrows the \
             native Vulkan device, and the feature would put every device of the build on \
             wgpu:\n{tree}"
        );
        assert!(
            !links_wgpu(&tree),
            "the shipping decoder graph must not link wgpu for {target}:\n{tree}"
        );
    }
}

/// Shipping features for `target`, excluding development dependencies.
fn feature_tree(root: &Path, package: &str, target: &str, extra: &[&str]) -> String {
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let output = Command::new(&cargo)
        .current_dir(root)
        .args(["tree", "-p", package, "--target", target])
        .args([
            "-e",
            "normal,build",
            "--prefix",
            "none",
            "--format",
            "{p}\t{f}",
        ])
        .args(extra)
        .output()
        .unwrap_or_else(|err| panic!("{cargo} tree -p {package} should run: {err}"));
    assert!(
        output.status.success(),
        "cargo tree -p {package} --target {target} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("cargo tree should print utf-8")
}

fn enables_wgpu(tree: &str) -> bool {
    tree.lines()
        .filter_map(|line| line.split_once('\t'))
        .any(|(package, features)| {
            package.split_whitespace().next() == Some("acacia-gpu")
                && features
                    .split(',')
                    .any(|feature| feature.split_whitespace().next() == Some("wgpu"))
        })
}

fn links_wgpu(tree: &str) -> bool {
    tree.lines()
        .any(|line| line.split_whitespace().next() == Some("wgpu"))
}

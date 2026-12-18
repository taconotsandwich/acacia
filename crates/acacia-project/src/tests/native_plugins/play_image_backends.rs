use std::collections::BTreeSet;
use std::path::Path;

use acacia_asset::RuntimeRole;

use super::{EngineSource, ProjectTestImage, ScriptImageMode, render};
use crate::manifest::ProjectManifest;

#[test]
fn play_child_links_the_editor_graphics_backends() {
    let root = EngineSource::editor_root().unwrap();
    let project = ProjectManifest::from_toml(
        "[project]\nname = \"rendering-host\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = [\"acacia-rendering\"]\n",
    )
    .unwrap();
    let (play, _) = render(
        &EngineSource::editor_root().unwrap(),
        &root,
        &[],
        RuntimeRole::Client,
        ScriptImageMode::Play,
        ProjectTestImage::None,
        &project,
    )
    .unwrap();
    let editor = format!(
        "[package]\nname = \"editor-backend-probe\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
         [workspace]\n[dependencies.acacia-editor-app]\npath = {:?}\n",
        root.join("crates/acacia-editor-app")
    );
    let player = format!(
        "[package]\nname = \"player-backend-probe\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\
         [workspace]\n[dependencies.acacia-runtime]\npath = {:?}\ndefault-features = false\nfeatures = [\"acacia-rendering\"]\n",
        root.join("crates/acacia-runtime")
    );
    for target in [
        "x86_64-unknown-linux-gnu",
        "aarch64-apple-darwin",
        "x86_64-pc-windows-msvc",
    ] {
        let editor = graphics_backends(&editor, &root, target);
        assert_eq!(
            graphics_backends(&play, &root, target),
            editor,
            "Play and editor must link the same graphics backends on {target}"
        );
        let player = graphics_backends(&player, &root, target);
        assert_eq!(player.len(), 1, "players link one backend on {target}");
        assert_eq!(
            player,
            editor
                .into_iter()
                .filter(|backend| backend != "acacia-rhi-wgpu")
                .collect(),
            "players keep the target's native backend on {target}"
        );
    }
}

fn graphics_backends(manifest: &str, root: &Path, target: &str) -> BTreeSet<String> {
    let probe = tempfile::tempdir().unwrap();
    std::fs::create_dir(probe.path().join("src")).unwrap();
    std::fs::write(probe.path().join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(probe.path().join("Cargo.toml"), manifest).unwrap();
    std::fs::copy(root.join("Cargo.lock"), probe.path().join("Cargo.lock")).unwrap();
    // Development and host build dependencies are not linked into the executable.
    // Other targets' crates may be absent from this host's cache, so Cargo may
    // download them.
    let output = std::process::Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args([
            "tree",
            "--prefix",
            "depth",
            "--edges",
            "normal",
            "--format",
            "{p}",
            "--target",
            target,
            "--manifest-path",
        ])
        .arg(probe.path().join("Cargo.toml"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let tree = String::from_utf8(output.stdout).unwrap();
    let mut gpu_depth = None;
    let mut backends = BTreeSet::new();
    for line in tree.lines() {
        let prefix = line.bytes().take_while(|byte| byte.is_ascii_digit()).count();
        if prefix == 0 {
            continue;
        }
        let (depth, package) = line.split_at(prefix);
        let depth = depth.parse::<usize>().unwrap();
        let name = package.split_whitespace().next().unwrap_or_default();
        if name == "acacia-gpu" && !line.ends_with("(*)") {
            gpu_depth = Some(depth);
        } else if let Some(gpu) = gpu_depth {
            if depth <= gpu {
                gpu_depth = None;
            } else if depth == gpu + 1 && name.starts_with("acacia-rhi-") {
                backends.insert(name.to_owned());
            }
        }
    }
    assert!(!backends.is_empty(), "no linked graphics backend in {tree}");
    backends
}

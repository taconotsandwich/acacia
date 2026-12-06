use super::{ScriptImageMode, render};
use crate::native_plugins::EngineSource;

fn test_play_manifest() -> toml::Table {
    let root = EngineSource::editor_root().unwrap();
    let (manifest, _) = render(
        &root,
        &root,
        &[],
        false,
        ScriptImageMode::Play,
        true,
        &Default::default(),
    )
    .unwrap();
    toml::from_str(&manifest).unwrap()
}

#[test]
fn a_test_play_image_builds_no_import_worker_and_needs_no_media_codecs() {
    let manifest = test_play_manifest();
    let dependencies = manifest["dependencies"].as_table().unwrap();
    for name in ["acacia-import", "acacia-script-cs", "acacia-process-supervisor"] {
        assert!(
            !dependencies.contains_key(name),
            "the test image declares {name}, which only an import worker needs"
        );
    }
    assert!(
        !manifest.contains_key("bin"),
        "the test image declares a bin besides the Play image's own: {:?}",
        manifest.get("bin")
    );
}

#[test]
fn a_test_play_images_resolved_graph_excludes_ffmpeg_bindings() {
    let root = EngineSource::editor_root().unwrap();
    let (manifest, _) = render(
        &root,
        &root,
        &[],
        false,
        ScriptImageMode::Play,
        true,
        &Default::default(),
    )
    .unwrap();
    let probe = tempfile::tempdir().unwrap();
    std::fs::create_dir(probe.path().join("src")).unwrap();
    std::fs::write(probe.path().join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(probe.path().join("Cargo.toml"), manifest).unwrap();
    std::fs::copy(root.join("Cargo.lock"), probe.path().join("Cargo.lock")).unwrap();
    let output = std::process::Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args(["tree", "--prefix", "none", "--edges", "normal,build", "--format", "{p}"])
        .arg("--manifest-path")
        .arg(probe.path().join("Cargo.toml"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let tree = String::from_utf8(output.stdout).unwrap();
    assert!(
        tree.contains("acacia-play-child "),
        "the probe resolved no Play image: {tree}"
    );
    for name in ["ffmpeg-sys-next", "acacia-video"] {
        assert!(
            !tree.lines().any(|line| line.starts_with(&format!("{name} "))),
            "a test Play image resolves {name}, which a machine without FFmpeg cannot build"
        );
    }
}

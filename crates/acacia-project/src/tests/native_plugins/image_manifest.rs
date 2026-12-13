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

#[test]
fn generated_images_use_only_the_selected_play_switches() {
    let root = EngineSource::editor_root().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let defaults = [
        "async-loading",
        "audio-analysis",
        "audio-convolution",
        "audio-flac",
        "audio-mp3",
        "audio-opus",
        "audio-qoa",
        "audio-vorbis",
        "audio-wav",
        "concurrent-registry",
        "gamepad",
        "input-maps",
        "lockfree-handles",
        "node-references",
        "parallel",
        "runtime-codecs",
        "submit-validation",
    ];
    let switches = [
        ("async_loading", Some("async-loading")),
        ("submit_validation", Some("submit-validation")),
        ("runtime_codecs", Some("runtime-codecs")),
        ("parallel", Some("parallel")),
        ("input_maps", Some("input-maps")),
        ("lockfree_handles", Some("lockfree-handles")),
        ("concurrent_assets", Some("concurrent-registry")),
        ("audio_vorbis", Some("audio-vorbis")),
        ("audio_wav", Some("audio-wav")),
        ("audio_flac", Some("audio-flac")),
        ("audio_mp3", Some("audio-mp3")),
        ("audio_opus", Some("audio-opus")),
        ("audio_qoa", Some("audio-qoa")),
        ("audio_convolution", Some("audio-convolution")),
        ("audio_analysis", Some("audio-analysis")),
        ("audio_hrtf", Some("audio-hrtf")),
        ("physics3d_parallel", Some("physics3d-parallel")),
        ("audio_asio", Some("audio-asio")),
        ("audio_jack", Some("audio-jack")),
        ("audio_pipewire", Some("audio-pipewire")),
        ("audio_pulseaudio", Some("audio-pulseaudio")),
        ("gamepad", Some("gamepad")),
        ("node_references", Some("node-references")),
        ("audio_web_worklet", None),
        ("hot_reload", None),
        ("linux_x11", None),
        ("linux_wayland", None),
        ("linux_decorations", None),
        ("platform_accessibility", None),
    ];
    let project = "[project]\nname = \"feature-test\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []";
    let assert_selection = |project: &str, expected: &[&str]| {
        let project = crate::manifest::ProjectManifest::from_toml(project).unwrap();
        for tests in [false, true] {
            for mode in [ScriptImageMode::Play, ScriptImageMode::Inspection] {
                let (manifest, main) = render(workspace.path(), &root, &[], false, mode, tests, &project).unwrap();
                assert!(!main.contains("extern crate project_script_"));
                let manifest: toml::Table = toml::from_str(&manifest).unwrap();
                let dependencies = manifest["dependencies"].as_table().unwrap();
                let child = &dependencies["acacia-play-child"]["features"];
                if mode == ScriptImageMode::Inspection {
                    assert_eq!(dependencies.len(), 1);
                    assert!(child.as_array().unwrap().is_empty());
                    continue;
                }
                assert_eq!(dependencies.len(), 2);
                let backend = if tests { "project-tests" } else { "play-backend" };
                assert_eq!(
                    child.as_array().unwrap(),
                    &[toml::Value::from(backend), "dimension-2d".into(), "dimension-3d".into(),]
                );
                let runtime = &dependencies["acacia-runtime"];
                assert_eq!(runtime["default-features"].as_bool(), Some(false));
                let actual: Vec<_> = runtime["features"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|feature| feature.as_str().unwrap())
                    .collect();
                assert_eq!(actual, expected, "{project:?}");
            }
        }
    };
    assert_selection(project, &defaults);
    let selection = |only| {
        let mut source = format!("{project}\n[build.features]\ntracing_level = \"off\"\n");
        for (switch, _) in switches {
            use std::fmt::Write as _;
            writeln!(&mut source, "{switch} = {}", Some(switch) == only).unwrap();
        }
        source
    };
    let all_off = selection(None);
    assert_selection(&all_off, &[]);
    let audio = all_off.replace("enabled = []", "enabled = [\"acacia-audio\"]");
    assert_all_off_runtime_graph(&root, workspace.path(), &audio);
    for (switch, feature) in switches {
        assert_selection(&selection(Some(switch)), feature.as_slice());
    }
}

fn assert_all_off_runtime_graph(root: &std::path::Path, workspace: &std::path::Path, project: &str) {
    let project = crate::manifest::ProjectManifest::from_toml(project).unwrap();
    let (manifest, main) = render(workspace, root, &[], false, ScriptImageMode::Play, false, &project).unwrap();
    std::fs::create_dir(workspace.join("src")).unwrap();
    std::fs::write(workspace.join("src/main.rs"), main).unwrap();
    std::fs::write(workspace.join("Cargo.toml"), manifest).unwrap();
    std::fs::copy(root.join("Cargo.lock"), workspace.join("Cargo.lock")).unwrap();

    let mut command = std::process::Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command
        .current_dir(workspace)
        .args(["tree", "--offline", "-p", "acacia-project-play"]);
    let output = command.output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let output = command
        .args([
            "--locked",
            "-e",
            "features,no-dev",
            "-i",
            "acacia-runtime",
            "--depth",
            "1",
            "--prefix",
            "none",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let tree = String::from_utf8(output.stdout).unwrap();
    for feature in [
        "parallel",
        "input-maps",
        "audio-vorbis",
        "audio-wav",
        "audio-flac",
        "audio-mp3",
        "audio-opus",
        "audio-qoa",
        "audio-convolution",
        "audio-analysis",
    ] {
        assert!(
            !tree.contains(&format!("acacia-runtime feature \"{feature}\"")),
            "{tree}"
        );
    }
    for feature in [
        "linux-x11",
        "linux-wayland",
        "linux-decorations",
        "platform-accessibility",
    ] {
        assert!(
            tree.contains(&format!("acacia-runtime feature \"{feature}\"")),
            "{tree}"
        );
    }
    println!("{tree}");
}

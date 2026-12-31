use acacia_asset::RuntimeRole;

use super::{ProjectTestImage, ScriptImageMode, render};
use crate::native_plugins::EngineSource;

fn test_play_manifest() -> toml::Table {
    let root = EngineSource::editor_root().unwrap();
    let (manifest, _) = render(
        &root,
        &root,
        &[],
        RuntimeRole::Client,
        ScriptImageMode::Play,
        ProjectTestImage::App,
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
        RuntimeRole::Client,
        ScriptImageMode::Play,
        ProjectTestImage::App,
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
    let project = "[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []";
    let assert_selection = |project: &str, expected: &[&str]| {
        let project = crate::manifest::ProjectManifest::from_toml(project).unwrap();
        for tests in [ProjectTestImage::None, ProjectTestImage::App, ProjectTestImage::Editor] {
            for mode in [ScriptImageMode::Play, ScriptImageMode::Inspection] {
                let (manifest, main) =
                    render(workspace.path(), &root, &[], RuntimeRole::Client, mode, tests, &project).unwrap();
                assert!(!main.contains("extern crate project_script_"));
                let manifest: toml::Table = toml::from_str(&manifest).unwrap();
                let dependencies = manifest["dependencies"].as_table().unwrap();
                let child = &dependencies["acacia-play-child"]["features"];
                if mode == ScriptImageMode::Inspection {
                    assert_eq!(dependencies.len(), 1);
                    assert!(child.as_array().unwrap().is_empty());
                    continue;
                }
                assert_eq!(dependencies.len(), if tests.is_enabled() { 3 } else { 2 });
                if tests.is_enabled() {
                    assert!(dependencies.contains_key("acacia-test"));
                }
                let backend = tests.child_backend_feature();
                let mut expected_child = vec![toml::Value::from(backend), "dimension-2d".into(), "dimension-3d".into()];
                for feature in super::CHILD_SWITCH_FEATURES {
                    if expected.contains(&feature) {
                        expected_child.push(feature.into());
                    }
                }
                expected_child.push("presentation".into());
                assert_eq!(child.as_array().unwrap(), &expected_child, "{project:?}");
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
    let graph_project = all_off.replace(
        "enabled = []",
        "enabled = [\"acacia-audio\", \"acacia-input\", \"acacia-rendering2d\", \"acacia-rendering3d\", \"acacia-ui\"]",
    );
    assert_all_off_runtime_graph(&root, &graph_project, ProjectTestImage::None);
    assert_all_off_runtime_graph(&root, &graph_project, ProjectTestImage::App);
    for (switch, feature) in switches {
        assert_selection(&selection(Some(switch)), feature.as_slice());
    }
}

#[test]
fn child_capability_switches_cover_defaults_each_off_alone_and_all_off() {
    let root = EngineSource::editor_root().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let base = "[engine]\nversion = \"0.1.0\"\n\
                [engine.packages]\nenabled = [\"acacia-input\"]\n";
    let cases: &[(&str, &[&str])] = &[
        ("", &["gamepad", "input-maps", "node-references"]),
        (
            "[build.features]\nnode_references = true\n",
            &["gamepad", "input-maps", "node-references"],
        ),
        (
            "[build.features]\ngamepad = false\n",
            &["input-maps", "node-references"],
        ),
        (
            "[build.features]\ninput_maps = false\n",
            &["gamepad", "node-references"],
        ),
        (
            "[build.features]\nnode_references = false\n",
            &["gamepad", "input-maps"],
        ),
        (
            "[build.features]\ngamepad = false\ninput_maps = false\nnode_references = false\n",
            &[],
        ),
    ];

    for &(extra, expected_switches) in cases {
        let project = crate::manifest::ProjectManifest::from_toml(&format!("{base}{extra}")).unwrap();
        for tests in [ProjectTestImage::None, ProjectTestImage::App, ProjectTestImage::Editor] {
            for mode in [ScriptImageMode::Play, ScriptImageMode::Inspection] {
                let (manifest, _) =
                    render(workspace.path(), &root, &[], RuntimeRole::Client, mode, tests, &project).unwrap();
                let manifest: toml::Table = toml::from_str(&manifest).unwrap();
                let dependencies = manifest["dependencies"].as_table().unwrap();
                let child: Vec<_> = dependencies["acacia-play-child"]["features"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|value| value.as_str().unwrap())
                    .collect();
                if mode == ScriptImageMode::Inspection {
                    assert!(child.is_empty(), "inspection image must stay bare for {extra:?}");
                    assert!(!dependencies.contains_key("acacia-runtime"));
                    continue;
                }
                let backend = tests.child_backend_feature();
                let mut expected_child = vec![backend, "dimension-2d", "dimension-3d"];
                expected_child.extend_from_slice(expected_switches);
                expected_child.extend(["presentation", "editor-package-acacia-input"]);
                assert_eq!(child, expected_child, "tests={tests:?}, {extra:?}");

                let runtime: Vec<_> = dependencies["acacia-runtime"]["features"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|value| value.as_str().unwrap())
                    .collect();
                for feature in super::CHILD_SWITCH_FEATURES {
                    assert_eq!(
                        runtime.contains(&feature),
                        expected_switches.contains(&feature),
                        "tests={tests:?}, feature={feature}, {extra:?}"
                    );
                }
            }
        }
    }
}

fn assert_all_off_runtime_graph(root: &std::path::Path, project: &str, tests: ProjectTestImage) {
    let workspace = tempfile::tempdir().unwrap();
    let workspace = workspace.path();
    let project = crate::manifest::ProjectManifest::from_toml(project).unwrap();
    let (manifest, main) = render(
        workspace,
        root,
        &[],
        RuntimeRole::Client,
        ScriptImageMode::Play,
        tests,
        &project,
    )
    .unwrap();
    std::fs::create_dir(workspace.join("src")).unwrap();
    std::fs::write(workspace.join("src/main.rs"), main).unwrap();
    std::fs::write(workspace.join("Cargo.toml"), manifest).unwrap();
    std::fs::copy(root.join("Cargo.lock"), workspace.join("Cargo.lock")).unwrap();

    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = std::process::Command::new(&cargo)
        .current_dir(workspace)
        .args(["tree", "--offline", "-p", "acacia-project-play"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    let inverse = |target: &str| {
        std::process::Command::new(&cargo)
            .current_dir(workspace)
            .args([
                "tree",
                "--offline",
                "--locked",
                "-p",
                "acacia-project-play",
                "-e",
                "features,no-dev",
                "-i",
                target,
                "--depth",
                "1",
                "--prefix",
                "none",
            ])
            .output()
            .unwrap()
    };

    let runtime_output = inverse("acacia-runtime");
    assert!(
        runtime_output.status.success(),
        "{}",
        String::from_utf8_lossy(&runtime_output.stderr)
    );
    let tree = String::from_utf8(runtime_output.stdout).unwrap();
    for feature in [
        "gamepad",
        "input-maps",
        "node-references",
        "parallel",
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

    let gilrs_output = inverse("gilrs");
    assert!(
        !gilrs_output.status.success(),
        "gilrs must not appear in an all-off Play graph:\n{}",
        String::from_utf8_lossy(&gilrs_output.stdout)
    );

    let input_output = inverse("acacia-input");
    assert!(
        input_output.status.success(),
        "{}",
        String::from_utf8_lossy(&input_output.stderr)
    );
    let input_tree = String::from_utf8(input_output.stdout).unwrap();
    for feature in ["action-maps", "gilrs"] {
        assert!(
            !input_tree.contains(&format!("acacia-input feature \"{feature}\"")),
            "{input_tree}"
        );
    }

    let node_output = inverse("acacia-node");
    assert!(
        node_output.status.success(),
        "{}",
        String::from_utf8_lossy(&node_output.stderr)
    );
    let node_tree = String::from_utf8(node_output.stdout).unwrap();
    assert!(
        !node_tree.contains("acacia-node feature \"node-references\""),
        "{node_tree}"
    );
}

#[test]
fn counting_allocator_is_installed_only_in_project_test_play_images() {
    let root = EngineSource::editor_root().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let manifest =
        crate::manifest::ProjectManifest::from_toml("[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []")
            .unwrap();
    let (_, play_main) = render(
        workspace.path(),
        &root,
        &[],
        RuntimeRole::Client,
        ScriptImageMode::Play,
        ProjectTestImage::None,
        &manifest,
    )
    .unwrap();
    assert!(
        !play_main.contains("ProcessCountingAllocator") && !play_main.contains("global_allocator"),
        "normal editor Play image must not install the counting allocator"
    );
    for tests in [ProjectTestImage::App, ProjectTestImage::Editor] {
        let (_, inspect_main) = render(
            workspace.path(),
            &root,
            &[],
            RuntimeRole::Client,
            ScriptImageMode::Inspection,
            tests,
            &manifest,
        )
        .unwrap();
        assert!(
            !inspect_main.contains("ProcessCountingAllocator") && !inspect_main.contains("global_allocator"),
            "{tests:?} inspection image must not install ProcessCountingAllocator"
        );
        let (_, test_main) = render(
            workspace.path(),
            &root,
            &[],
            RuntimeRole::Client,
            ScriptImageMode::Play,
            tests,
            &manifest,
        )
        .unwrap();
        assert!(
            test_main.contains("#[global_allocator]")
                && test_main.contains("acacia_test::engine::ProcessCountingAllocator"),
            "{tests:?} test worker image must install ProcessCountingAllocator directly"
        );
    }

    std::fs::write(workspace.path().join("Cargo.toml"), "[workspace]\nmembers = []\n").unwrap();
    let plugin_dir = workspace.path().join("custom_alloc");
    std::fs::create_dir_all(plugin_dir.join("src")).unwrap();
    std::fs::write(
        plugin_dir.join("src/lib.rs"),
        "#[cfg(test)]\n#[global_allocator]\nstatic PROJECT_ALLOC: std::alloc::System = std::alloc::System;\n",
    )
    .unwrap();
    let custom_alloc_plugin = crate::native_plugins::ResolvedNativePlugin {
        declared: crate::native_plugins::DeclaredNativePlugin {
            key: "custom_alloc".into(),
            package_name: "custom_alloc".into(),
            library_name: "custom_alloc".into(),
            crate_dir: plugin_dir.clone(),
            cargo_manifest: toml::from_str("[package]\nname = \"custom_alloc\"\n").unwrap(),
            features: Default::default(),
        },
        workspace_root: workspace.path().to_path_buf(),
        target_directory: workspace.path().join("target"),
        role: RuntimeRole::Client,
        links_script_api: true,
        engine_root: root.clone(),
    };
    assert_eq!(
        super::find_global_allocator_file(&plugin_dir),
        Some(std::path::PathBuf::from("src/lib.rs"))
    );
    let (_, skipped_main) = render(
        workspace.path(),
        &root,
        &[custom_alloc_plugin],
        RuntimeRole::Client,
        ScriptImageMode::Play,
        ProjectTestImage::App,
        &manifest,
    )
    .unwrap();
    assert!(
        !skipped_main.contains("static TEST_ALLOCATOR")
            && !skipped_main.lines().any(|line| line.trim() == "#[global_allocator]"),
        "Play test image must skip #[global_allocator] when a project plugin defines one: {skipped_main}"
    );
    assert!(
        skipped_main.contains("record_omission_reason")
            && skipped_main.contains("custom_alloc")
            && skipped_main.contains("src/lib.rs"),
        "Play test image must record the plugin crate and file in record_omission_reason: {skipped_main}"
    );

    // Comments, normal strings, raw strings, byte/C raw strings, char literals
    // including '"', and lifetimes must not trigger false positives.
    for clean_source in [
        "// #[global_allocator]\n/* #[global_allocator] */\nconst S: &str = \"#[global_allocator]\";\n",
        "const Q: char = '\"';\nconst S: &str = \"#[global_allocator]\";\n",
        "const BQ: u8 = b'\"';\nconst S: &str = \"#[global_allocator]\";\n",
        "const R0: &str = r\"#[global_allocator]\";\n",
        "const R1: &str = r#\"hello \" #[global_allocator] world\"#;\n",
        "const R2: &str = r##\"foo \"# #[global_allocator] bar\"##;\n",
        "const BR: &[u8] = br#\"#[global_allocator]\"#;\n",
        "const CR: &core::ffi::CStr = cr#\"#[global_allocator]\"#;\n",
        "fn lifetime<'a>(s: &'a str) -> &'a str { let _ = \"#[global_allocator]\"; s }\n",
    ] {
        assert!(
            !super::source_defines_global_allocator(clean_source),
            "false positive on: {clean_source}"
        );
    }

    for positive_source in [
        "const Q: char = '\"';\n#[global_allocator]\nstatic A: System = System;\n",
        "const R: &str = r#\"ok\"#;\n#[cfg(test)]\n#[global_allocator]\nstatic A: System = System;\n",
        "#[cfg_attr(not(test), global_allocator)]\nstatic A: System = System;\n",
    ] {
        assert!(
            super::source_defines_global_allocator(positive_source),
            "missed allocator in: {positive_source}"
        );
    }

    let note = super::duplicate_global_allocator_note("error[E0152]: duplicate lang item `global_allocator`")
        .expect("E0152 note");
    assert!(note.contains("ProcessCountingAllocator"), "{note}");
    assert!(note.contains("removing #[global_allocator]"), "{note}");
    assert!(
        !note.contains("#[cfg(not(feature = \"acacia-tests\"))]"),
        "advice must not suggest cfg-gating a plugin's own #[global_allocator]: {note}"
    );
    assert_eq!(super::duplicate_global_allocator_note("error: unrelated"), None);
}

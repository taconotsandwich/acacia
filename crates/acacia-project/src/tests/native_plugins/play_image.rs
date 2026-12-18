use super::*;
use crate::native_plugins::DeclaredNativePlugin;
use acacia_script_manifest::{SCRIPT_ABI_REVISION, SCRIPT_MANIFEST_JSON_SCHEMA, ScriptManifestJson};
use std::os::unix::fs::PermissionsExt;

#[path = "play_image/process_fixture.rs"]
mod process_fixture;
use process_fixture::run_in_subprocess;

fn fixture() -> (tempfile::TempDir, ProjectImageBuild) {
    let project = tempfile::tempdir().unwrap();
    let build = fixture_build(project.path(), "");
    (project, build)
}

fn fixture_build(project: &Path, switches: &str) -> ProjectImageBuild {
    write_project(project, switches);
    crate::cargo_workspace::write_default(project, &[]).unwrap();
    let build = ProjectImageBuild::generate(
        project,
        &[],
        ProjectImageBuildOptions {
            target: None,
            release: false,
            role: RuntimeRole::Client,
            mode: ScriptImageMode::Play,
            tests: ProjectTestImage::None,
        },
        None,
        &|| false,
    )
    .unwrap();
    std::fs::create_dir_all(build.binary.parent().unwrap()).unwrap();
    build
}

fn write_project(project: &Path, switches: &str) {
    std::fs::write(
        project.join("acacia.toml"),
        format!(
            "[project]\nname = \"publication\"\n[engine]\nversion = \"0.1.0\"\n\
         [engine.packages]\nenabled = []\n[build.features]\n{switches}"
        ),
    )
    .unwrap();
}

/// The bins a build command names with `--bin`.
fn built_bins(command: &std::process::Command) -> Vec<&std::ffi::OsStr> {
    let arguments: Vec<_> = command.get_args().collect();
    arguments
        .windows(2)
        .filter(|pair| pair[0] == "--bin")
        .map(|pair| pair[1])
        .collect()
}

fn manifest_emission() -> String {
    let manifest = ScriptManifestJson {
        schema: SCRIPT_MANIFEST_JSON_SCHEMA,
        abi_revision: SCRIPT_ABI_REVISION,
        scripts: Vec::new(),
        data: Vec::new(),
        zone_schemas: Vec::new(),
    };
    format!("printf '%s' '{}' > \"$2\"", manifest.to_canonical_json().unwrap())
}

fn emitter(build: &ProjectImageBuild, body: &str) {
    std::fs::write(&build.binary, format!("#!/bin/sh\nif [ \"$1\" = --emit-editor-declarations ]; then printf '%s' '{{}}' > \"$2\"; exit 0; fi\n{body}\n")).unwrap();
    std::fs::set_permissions(&build.binary, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn failed_or_invalid_metadata_preserves_the_published_image() {
    if run_in_subprocess() {
        return;
    }
    let (temp, build) = fixture();
    emitter(&build, &manifest_emission());
    let first = build.publish(None, &|| false).unwrap();
    let descriptor = std::fs::read(build.root.join("current.json")).unwrap();
    for body in ["exit 2", "printf '%s' 'invalid json' > \"$2\""] {
        emitter(&build, body);
        assert!(build.publish(None, &|| false).is_err());
        assert_eq!(std::fs::read(build.root.join("current.json")).unwrap(), descriptor);
        assert_eq!(
            ProjectPlayImage::load(temp.path()).unwrap().executable,
            first.executable
        );
    }
}

fn load_for_play(project: &Path) -> Result<ProjectPlayImage, PlayImageError> {
    let manifest = ProjectManifest::load(project).unwrap();
    ProjectPlayImage::load_for_play(project, &manifest, &[]).map(Option::unwrap)
}

#[test]
fn selection_changes_require_a_new_image_but_equivalent_edits_keep_it() {
    if run_in_subprocess() {
        return;
    }
    let project = tempfile::tempdir().unwrap();
    let build = fixture_build(project.path(), "async_loading = false");
    emitter(&build, &manifest_emission());
    let first = build.publish(None, &|| false).unwrap();
    let pointer = build.root.join("current.json");
    let before = std::fs::read(&pointer).unwrap();

    write_project(
        project.path(),
        "async_loading = false\nlinux_x11 = false\nhot_reload = false\ntracing_level = \"off\"",
    );
    assert_eq!(load_for_play(project.path()).unwrap().executable, first.executable);
    assert_eq!(std::fs::read(&pointer).unwrap(), before);
    drop(build);

    let build = fixture_build(project.path(), "parallel = false");
    assert!(matches!(
        load_for_play(project.path()),
        Err(PlayImageError::InputsChanged)
    ));
    emitter(&build, "exit 9");
    let error = build.publish(None, &|| false).unwrap_err();
    assert!(
        matches!(
            error,
            PlayImageBuildError::MetadataNonZeroExit { status, .. } if status.code() == Some(9)
        ),
        "{error}"
    );
    assert_eq!(std::fs::read(&pointer).unwrap(), before);
    emitter(&build, &format!("{}\nexit 0", manifest_emission()));
    let second = build.publish(None, &|| false).unwrap();
    assert_ne!(second.executable, first.executable);
    assert_ne!(std::fs::read(&pointer).unwrap(), before);
    assert_eq!(load_for_play(project.path()).unwrap().executable, second.executable);
}

#[test]
fn switch_edits_during_a_build_cannot_publish_the_stale_image() {
    if run_in_subprocess() {
        return;
    }
    let project = tempfile::tempdir().unwrap();
    let build = fixture_build(project.path(), "async_loading = false");
    emitter(&build, &manifest_emission());
    build.publish(None, &|| false).unwrap();
    let pointer = build.root.join("current.json");
    let before = std::fs::read(&pointer).unwrap();
    drop(build);

    let build = fixture_build(project.path(), "parallel = false");
    write_project(project.path(), "parallel = false\nasync_loading = false");
    emitter(&build, &format!("{}\nexit 0", manifest_emission()));
    let error = build.publish(None, &|| false).unwrap_err();
    assert!(
        matches!(error, PlayImageBuildError::InputsChangedDuringBuild),
        "{error}"
    );
    assert_eq!(std::fs::read(pointer).unwrap(), before);
    assert!(matches!(
        load_for_play(project.path()),
        Err(PlayImageError::InputsChanged)
    ));
}

#[test]
fn a_descriptor_cannot_select_an_executable_outside_its_project_images() {
    if run_in_subprocess() {
        return;
    }
    let (temp, build) = fixture();
    emitter(&build, &manifest_emission());
    let mut image = build.publish(None, &|| false).unwrap();
    ProjectPlayImage::load(temp.path()).unwrap();
    let outside = temp.path().join("outside");
    std::fs::write(&outside, "outside executable").unwrap();
    let link = image.executable.with_file_name("redirect");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    image.executable = link;
    let receipt = PlayImageReceipt {
        image,
        input_fingerprint: build.inputs.fingerprint().unwrap(),
    };
    std::fs::write(build.root.join("current.json"), serde_json::to_vec(&receipt).unwrap()).unwrap();
    assert!(ProjectPlayImage::load(temp.path()).is_err());
}

#[test]
fn server_metadata_does_not_replace_the_client_play_image() {
    if run_in_subprocess() {
        return;
    }
    let (temp, mut build) = fixture();
    emitter(&build, &manifest_emission());
    let client = build.publish(None, &|| false).unwrap();
    build.role = RuntimeRole::Server;
    emitter(&build, &format!("{}\nexit 0", manifest_emission()));
    let server = build.publish(None, &|| false).unwrap();
    assert_ne!(client.executable, server.executable);
    assert_eq!(
        ProjectPlayImage::load(temp.path()).unwrap().executable,
        client.executable
    );
}

#[test]
fn inspection_publishes_metadata_without_replacing_editor_play() {
    if run_in_subprocess() {
        return;
    }
    let (temp, play) = fixture();
    let valid = manifest_emission();
    emitter(&play, &valid);
    let current = play.publish(None, &|| false).unwrap();
    let descriptor = std::fs::read(play.root.join("current.json")).unwrap();
    for tests in [ProjectTestImage::None, ProjectTestImage::App, ProjectTestImage::Editor] {
        let inspection = ProjectImageBuild::generate(
            temp.path(),
            &[],
            ProjectImageBuildOptions {
                target: None,
                release: false,
                role: RuntimeRole::Client,
                mode: ScriptImageMode::Inspection,
                tests,
            },
            None,
            &|| false,
        )
        .unwrap();
        let command = inspection.command().unwrap();
        assert_eq!(built_bins(&command), [inspection.mode.name()]);
        std::fs::create_dir_all(inspection.binary.parent().unwrap()).unwrap();
        emitter(&inspection, &valid);
        let inspected = inspection.publish(None, &|| false).unwrap();
        assert_eq!(
            std::fs::read(inspected.manifest).unwrap(),
            std::fs::read(&current.manifest).unwrap()
        );
        assert!(!inspection.root.join("current.json").exists());
    }
    assert_eq!(std::fs::read(play.root.join("current.json")).unwrap(), descriptor);
    assert_eq!(
        ProjectPlayImage::load(temp.path()).unwrap().executable,
        current.executable
    );
}

#[test]
fn generated_images_share_registration_linking_and_only_play_links_the_backend() {
    for mode in [ScriptImageMode::Play, ScriptImageMode::Inspection] {
        let (manifest, _) = render(
            &EngineSource::editor_root().unwrap(),
            &EngineSource::editor_root().unwrap(),
            &[],
            RuntimeRole::Client,
            mode,
            ProjectTestImage::None,
            &Default::default(),
        )
        .unwrap();
        let manifest: toml::Table = toml::from_str(&manifest).unwrap();
        let child = &manifest["dependencies"]["acacia-play-child"];
        assert_eq!(child["default-features"].as_bool(), Some(false));
        let features = child["features"].as_array().unwrap();
        let expected: Vec<toml::Value> = if mode == ScriptImageMode::Play {
            vec![
                "play-backend".into(),
                "dimension-2d".into(),
                "dimension-3d".into(),
                "gamepad".into(),
                "input-maps".into(),
                "node-references".into(),
            ]
        } else {
            vec![]
        };
        assert_eq!(features, &expected);
        assert!(manifest["package"].get("build").is_some());
    }
}

#[test]
fn failed_reexport_of_the_same_executable_preserves_both_current_documents() {
    if run_in_subprocess() {
        return;
    }
    let (temp, build) = fixture();
    let state = temp.path().join("export-state");
    std::fs::write(&state, "valid").unwrap();
    let source = format!(
        r##"#!/bin/sh
if [ "$1" = --emit-script-manifests ]; then
    {manifest_emission}
    exit 0
fi
case "$(cat {state:?})" in
    valid) printf '%s' '{{}}' > "$2" ;;
    invalid) printf '%s' 'invalid json' > "$2" ;;
    bad-dimension) printf '%s' '{{"nodeCreations":[{{"id":"bad","menuPath":"Create/Bad","displayName":"Bad","dimension":"4d","iconId":"","order":0,"placement":"none"}}]}}' > "$2" ;;
    failure) exit 2 ;;
    skip) exit 0 ;;
esac
"##,
        state = state.to_str().unwrap(),
        manifest_emission = manifest_emission(),
    );
    std::fs::write(&build.binary, source).unwrap();
    std::fs::set_permissions(&build.binary, std::fs::Permissions::from_mode(0o755)).unwrap();
    let first = build.publish(None, &|| false).unwrap();
    let descriptor = std::fs::read(build.root.join("current.json")).unwrap();
    let scripts = std::fs::read(&first.manifest).unwrap();
    let declarations = std::fs::read(&first.editor_declarations).unwrap();
    for state_value in ["invalid", "skip", "failure", "bad-dimension"] {
        std::fs::write(&state, state_value).unwrap();
        assert!(build.publish(None, &|| false).is_err(), "{state_value}");
        assert_eq!(std::fs::read(build.root.join("current.json")).unwrap(), descriptor);
        assert_eq!(std::fs::read(&first.manifest).unwrap(), scripts);
        assert_eq!(std::fs::read(&first.editor_declarations).unwrap(), declarations);
        assert_eq!(
            ProjectPlayImage::load(temp.path()).unwrap().executable,
            first.executable
        );
    }
}

#[test]
fn waiting_for_an_image_build_lock_obeys_the_original_deadline() {
    if run_in_subprocess() {
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let project_root = temp.path().canonicalize().unwrap();
    // Lock contention needs no engine checkout or generated image. Keep an
    // existing source file as the witness that a waiting build writes nothing.
    let (root, _held_lock) = lock_build(
        &project_root,
        ScriptImageMode::Play,
        ProjectTestImage::None,
        None,
        &|| false,
    )
    .unwrap();
    let source = root.join("source/src/main.rs");
    let original = b"fn main() {}\n";
    std::fs::write(&source, original).unwrap();
    let started = Instant::now();
    let error = ProjectImageBuild::generate(
        temp.path(),
        &[],
        ProjectImageBuildOptions {
            target: None,
            release: false,
            role: RuntimeRole::Client,
            mode: ScriptImageMode::Play,
            tests: ProjectTestImage::None,
        },
        Some(started + Duration::from_millis(40)),
        &|| false,
    )
    .err()
    .expect("second build must wait for the held lock");
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_process_error(&error, acacia_process_supervisor::ProcessRunErrorKind::Deadline);
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[test]
fn canceling_metadata_emission_keeps_the_previous_publication() {
    if run_in_subprocess() {
        return;
    }
    let (temp, build) = fixture();
    emitter(&build, &manifest_emission());
    let first = build.publish(None, &|| false).unwrap();
    let descriptor = std::fs::read(build.root.join("current.json")).unwrap();
    let started = temp.path().join("metadata-started");
    emitter(&build, &format!("printf started > {started:?}\nexec sleep 30"));
    let error = build
        .publish(Some(Instant::now() + Duration::from_secs(15)), &|| started.is_file())
        .unwrap_err();
    assert!(started.is_file(), "metadata process did not start: {error}");
    assert_process_error(&error, acacia_process_supervisor::ProcessRunErrorKind::Canceled);
    assert_eq!(std::fs::read(build.root.join("current.json")).unwrap(), descriptor);
    assert_eq!(
        ProjectPlayImage::load(temp.path()).unwrap().executable,
        first.executable
    );
}

#[test]
fn expired_publication_budget_does_not_launch_the_image() {
    if run_in_subprocess() {
        return;
    }
    let (temp, build) = fixture();
    let started = temp.path().join("metadata-started");
    emitter(&build, &format!("printf started > {started:?}"));
    let error = build.publish(Some(Instant::now()), &|| false).unwrap_err();
    assert_process_error(&error, acacia_process_supervisor::ProcessRunErrorKind::Deadline);
    assert!(!started.exists());
    assert!(!build.root.join("current.json").exists());
}

fn assert_process_error(error: &PlayImageBuildError, expected: acacia_process_supervisor::ProcessRunErrorKind) {
    let PlayImageBuildError::Process(process) = error else {
        panic!("expected a typed process failure: {error}");
    };
    assert_eq!(process.kind, expected);
    assert!(process.cleanup_complete, "{process}");
}

#[test]
fn generated_cargo_receives_the_identity_of_its_engine_checkout() {
    if run_in_subprocess() {
        return;
    }
    let (_project, build) = fixture();
    let command = build.command().unwrap();
    let encoded = command
        .get_envs()
        .find(|(name, _)| *name == acacia_engine_identity::ENGINE_IDENTITY_ENV)
        .and_then(|(_, value)| value)
        .unwrap();
    let supplied: EngineBuildIdentity = serde_json::from_str(encoded.to_str().unwrap()).unwrap();
    let expected = capture::from_source(&build.engine_root).unwrap();
    assert_eq!(supplied, expected);
    assert_eq!(supplied, build.engine_identity);
    assert_eq!(command.get_current_dir(), Some(build.project_root.as_path()));
    assert_ne!(build.engine_root, build.project_root);
}

#[test]
fn changed_engine_identity_blocks_compilation_and_publication() {
    if run_in_subprocess() {
        return;
    }
    let (project, mut build) = fixture();
    let export = tempfile::tempdir().unwrap();
    let stamp = export.path().join(acacia_engine_identity::ENGINE_IDENTITY_FILE);
    let first = EngineBuildIdentity::new("0.1.0".into(), "a".repeat(40), false).unwrap();
    capture::write(&stamp, &first).unwrap();
    build.engine_root = export.path().to_path_buf();
    build.engine_identity = capture::from_source(&build.engine_root).unwrap();
    emitter(&build, &manifest_emission());
    let image = build.publish(None, &|| false).unwrap();
    let publication = std::fs::read(build.root.join("current.json")).unwrap();
    let second = EngineBuildIdentity::new("0.1.0".into(), "b".repeat(40), false).unwrap();
    capture::write(&stamp, &second).unwrap();
    let command_err = build.command().unwrap_err();
    assert!(
        matches!(
            command_err,
            PlayImageBuildError::Capture(capture::CaptureError::IdentityChanged {
                ref expected,
                ref actual,
            }) if *expected == first && *actual == second
        ),
        "{command_err}"
    );
    let publish_err = build.publish(None, &|| false).unwrap_err();
    assert!(
        matches!(
            publish_err,
            PlayImageBuildError::Capture(capture::CaptureError::IdentityChanged {
                ref expected,
                ref actual,
            }) if *expected == first && *actual == second
        ),
        "{publish_err}"
    );
    assert_eq!(std::fs::read(build.root.join("current.json")).unwrap(), publication);
    let load_err = ProjectPlayImage::load(project.path()).unwrap_err();
    assert!(
        matches!(
            load_err,
            PlayImageError::EngineChanged {
                ref root,
                ref built,
                ref current,
            } if *root == build.engine_root && **built == first && **current == second
        ),
        "{load_err:?}"
    );
    assert_eq!(
        load_err.to_string(),
        format!(
            "project Play image was built against engine {first} at {}, which is now {second}; \
             rebuild the Play image",
            build.engine_root.display()
        )
    );
    assert!(image.executable.is_file());
}

#[test]
fn a_test_image_publishes_only_the_play_executable_and_its_metadata_keyed_by_its_digest() {
    if run_in_subprocess() {
        return;
    }
    let (temp, _) = fixture();
    let project_root = temp.path().canonicalize().unwrap();
    for (tests, subdir) in [
        (ProjectTestImage::App, "tests"),
        (ProjectTestImage::Editor, "editor-tests"),
    ] {
        let build = ProjectImageBuild::generate(
            temp.path(),
            &[],
            ProjectImageBuildOptions {
                target: None,
                release: false,
                role: RuntimeRole::Client,
                mode: ScriptImageMode::Play,
                tests,
            },
            None,
            &|| false,
        )
        .unwrap();
        assert_eq!(build.root, image_root(&project_root).join(subdir));
        let command = build.command().unwrap();
        assert_eq!(built_bins(&command), [build.mode.name()]);
        std::fs::create_dir_all(build.binary.parent().unwrap()).unwrap();
        emitter(&build, &manifest_emission());
        let image = build.publish(None, &|| false).unwrap();
        let directory = image.executable.parent().unwrap();
        assert_eq!(
            directory.file_name().unwrap().to_str().unwrap(),
            hash_file(&build.binary).unwrap().to_string()
        );
        let mut names: Vec<_> = std::fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                image.executable.file_name().unwrap().to_str().unwrap().to_owned(),
                "editor-declarations.json".to_owned(),
                "scripts.json".to_owned()
            ]
        );
    }
}

#[test]
fn test_feature_selection_respects_each_plugin_and_shipping_build() {
    let mut plugin = ResolvedNativePlugin {
        declared: DeclaredNativePlugin {
            key: "scripts".into(),
            package_name: "authored".into(),
            library_name: "authored".into(),
            crate_dir: PathBuf::from("/authored/scripts"),
            cargo_manifest: toml::from_str("[features]\nserver = []\nacacia-tests = []\n").unwrap(),
            features: Default::default(),
        },
        workspace_root: PathBuf::from("/authored"),
        target_directory: PathBuf::from("/authored/target"),
        links_script_api: true,
    };
    for role in [RuntimeRole::Client, RuntimeRole::Server] {
        for tests in [ProjectTestImage::None, ProjectTestImage::App, ProjectTestImage::Editor] {
            for mode in [ScriptImageMode::Play, ScriptImageMode::Inspection] {
                let (manifest, _) = render(
                    &EngineSource::editor_root().unwrap(),
                    &EngineSource::editor_root().unwrap(),
                    &[plugin.clone()],
                    role,
                    mode,
                    tests,
                    &Default::default(),
                )
                .unwrap();
                let manifest: toml::Table = toml::from_str(&manifest).unwrap();
                let dependency = &manifest["dependencies"]["project_script_0"];
                let selected = dependency
                    .get("features")
                    .and_then(toml::Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                assert_eq!(selected.contains(&"acacia-tests".into()), tests.is_enabled());
                assert_eq!(selected.contains(&"server".into()), role.is_server());
                assert_eq!(
                    dependency.get("default-features").and_then(toml::Value::as_bool),
                    role.is_server().then_some(false)
                );
                assert!(manifest["dependencies"].get("acacia-import").is_none());
                let child_features = manifest["dependencies"]["acacia-play-child"]
                    .get("features")
                    .and_then(toml::Value::as_array)
                    .unwrap();
                assert_eq!(
                    child_features.contains(&"project-tests".into()),
                    tests == ProjectTestImage::App && mode == ScriptImageMode::Play
                );
                assert_eq!(
                    child_features.contains(&"editor-project-tests".into()),
                    tests == ProjectTestImage::Editor && mode == ScriptImageMode::Play
                );
                if mode == ScriptImageMode::Inspection {
                    assert!(child_features.is_empty());
                    assert!(manifest.get("bin").is_none());
                }
            }
        }
    }
    plugin.declared.cargo_manifest = toml::from_str("[features]\nserver = []\n").unwrap();
    let (manifest, _) = render(
        &EngineSource::editor_root().unwrap(),
        &EngineSource::editor_root().unwrap(),
        &[plugin],
        RuntimeRole::Client,
        ScriptImageMode::Play,
        ProjectTestImage::App,
        &Default::default(),
    )
    .unwrap();
    let manifest: toml::Table = toml::from_str(&manifest).unwrap();
    assert!(manifest["dependencies"]["project_script_0"].get("features").is_none());
}

#[test]
fn an_optional_test_crate_is_linked_only_into_explicit_test_images() {
    let plugin = ResolvedNativePlugin {
        declared: DeclaredNativePlugin {
            key: "tests".into(),
            package_name: "authored-tests".into(),
            library_name: "authored_tests".into(),
            crate_dir: PathBuf::from("/authored/tests"),
            cargo_manifest: toml::from_str(
                "[features]\nacacia-tests = [\"dep:acacia-test\"]\n[dependencies]\nacacia-test = { version = \"0.1\", optional = true }\n",
            ).unwrap(),
            features: Default::default(),
        },
        workspace_root: PathBuf::from("/authored"),
        target_directory: PathBuf::from("/authored/target"),
        links_script_api: false,
    };
    for tests in [ProjectTestImage::None, ProjectTestImage::App, ProjectTestImage::Editor] {
        let selected = [plugin.clone()]
            .into_iter()
            .filter(|plugin| plugin.needs_script_host(tests.is_enabled()))
            .collect::<Vec<_>>();
        let (manifest, main) = render(
            &EngineSource::editor_root().unwrap(),
            &EngineSource::editor_root().unwrap(),
            &selected,
            RuntimeRole::Client,
            ScriptImageMode::Play,
            tests,
            &Default::default(),
        )
        .unwrap();
        let manifest: toml::Table = toml::from_str(&manifest).unwrap();
        let dependency = manifest["dependencies"].get("project_script_0");
        assert_eq!(dependency.is_some(), tests.is_enabled());
        assert_eq!(main.contains("extern crate project_script_0;"), tests.is_enabled());
        if let Some(dependency) = dependency {
            assert_eq!(dependency["package"].as_str(), Some("authored-tests"));
            assert_eq!(
                dependency["features"].as_array().unwrap(),
                &[toml::Value::String("acacia-tests".into())]
            );
        }
    }
    let mut no_tests = plugin.clone();
    no_tests.declared.cargo_manifest = toml::from_str("[features]\nserver = []\n").unwrap();
    assert!(!no_tests.needs_script_host(true));
    no_tests.links_script_api = true;
    assert!(no_tests.needs_script_host(false));
    assert!(no_tests.needs_script_host(true));
}

#[path = "play_image/locks.rs"]
mod locks;

fn publish_distinct(build: &ProjectImageBuild, body: &str) -> ProjectPlayImage {
    emitter(build, &format!("{}\n# {body}", manifest_emission()));
    build.publish(None, &|| false).unwrap()
}

fn image_directory(image: &ProjectPlayImage) -> &Path {
    image.executable.parent().unwrap()
}

#[test]
fn publishing_a_third_image_removes_the_oldest() {
    if run_in_subprocess() {
        return;
    }
    let (_temp, build) = fixture();
    let first = publish_distinct(&build, "first");
    let second = publish_distinct(&build, "second");
    assert!(image_directory(&first).is_dir());
    let third = publish_distinct(&build, "third");

    assert!(!image_directory(&first).exists());
    assert!(image_directory(&second).is_dir());
    assert!(image_directory(&third).is_dir());
}

#[test]
fn a_leased_image_survives_pruning_until_its_lease_drops() {
    if run_in_subprocess() {
        return;
    }
    let (_temp, build) = fixture();
    let first = publish_distinct(&build, "first");
    let lease = first.lease().unwrap();
    publish_distinct(&build, "second");
    publish_distinct(&build, "third");
    assert!(first.executable.is_file());
    drop(lease);

    let fourth = publish_distinct(&build, "fourth");

    assert!(!image_directory(&first).exists());
    assert!(fourth.executable.is_file());
    assert!(first.lease().is_err());
}

#[test]
fn the_image_just_published_is_never_removed_even_when_it_is_the_oldest() {
    if run_in_subprocess() {
        return;
    }
    let (_temp, build) = fixture();
    let first = publish_distinct(&build, "first");
    publish_distinct(&build, "second");
    publish_distinct(&build, "third");
    assert!(!image_directory(&first).exists());

    let again = publish_distinct(&build, "first");

    assert_eq!(again.executable, first.executable);
    assert!(again.executable.is_file());
}

#[test]
fn server_publications_never_remove_the_image_the_receipt_names() {
    if run_in_subprocess() {
        return;
    }
    let (temp, mut build) = fixture();
    let client = publish_distinct(&build, "client");
    build.role = RuntimeRole::Server;
    publish_distinct(&build, "server one");
    publish_distinct(&build, "server two");

    assert!(client.executable.is_file());
    assert_eq!(
        ProjectPlayImage::load(temp.path()).unwrap().executable,
        client.executable
    );
}

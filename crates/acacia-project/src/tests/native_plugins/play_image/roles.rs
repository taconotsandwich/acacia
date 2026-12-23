use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::native_plugins::build_runtime_plugins;

/// The Cargo the fake one stands in for, which still answers every query.
const REAL_CARGO: &str = "ACACIA_PLAY_IMAGE_FIXTURE_CARGO";

fn load_server_for_play(project: &Path) -> Result<ProjectPlayImage, PlayImageError> {
    ProjectPlayImage::load_server_for_play(project, &ProjectManifest::load(project).unwrap())
}

fn receipt(build: &ProjectImageBuild) -> Vec<u8> {
    std::fs::read(build.root.join("current.json")).unwrap()
}

#[test]
fn each_role_publishes_and_prunes_only_its_own_images() {
    if run_in_subprocess() {
        return;
    }
    let (temp, client) = fixture();
    let server = role_build(temp.path(), RuntimeRole::Server);
    let root = image_root(&temp.path().canonicalize().unwrap());
    assert_eq!(client.root, root);
    assert_eq!(server.root, root.join("server"));

    let client_image = publish_distinct(&client, "first");
    let client_receipt = receipt(&client);
    let server_images = ["first", "second", "third"].map(|body| publish_distinct(&server, body));
    assert_eq!(receipt(&client), client_receipt);
    assert_eq!(
        ProjectPlayImage::load(temp.path()).unwrap().executable,
        client_image.executable
    );
    assert_eq!(
        server_images.each_ref().map(|image| image_directory(image).is_dir()),
        [false, true, true]
    );

    let server_receipt = receipt(&server);
    let newest_client = ["second", "third"].map(|body| publish_distinct(&client, body));
    assert!(!image_directory(&client_image).exists());
    assert!(newest_client.iter().all(|image| image_directory(image).is_dir()));
    assert_eq!(receipt(&server), server_receipt);
    assert_eq!(
        load_server_for_play(temp.path()).unwrap().executable,
        server_images[2].executable
    );
    assert_eq!(
        ProjectPlayImage::load(temp.path()).unwrap().executable,
        newest_client[1].executable
    );
}

#[test]
fn a_server_runs_its_own_image_where_a_client_runs_the_prebuilt_child() {
    if run_in_subprocess() {
        return;
    }
    let (temp, client) = fixture();
    let manifest = ProjectManifest::load(temp.path()).unwrap();
    assert!(
        ProjectPlayImage::load_for_play(temp.path(), &manifest, &[])
            .unwrap()
            .is_none()
    );
    let receipt_path = client.root.join("server/current.json");
    let missing = load_server_for_play(temp.path()).unwrap_err();
    assert!(
        matches!(&missing, PlayImageError::ReadReceipt { path, .. } if *path == receipt_path),
        "{missing}"
    );

    let server = role_build(temp.path(), RuntimeRole::Server);
    let image = publish_distinct(&server, "server");
    assert_eq!(load_server_for_play(temp.path()).unwrap().executable, image.executable);
    assert!(
        ProjectPlayImage::load_for_play(temp.path(), &manifest, &[])
            .unwrap()
            .is_none()
    );
}

#[test]
fn changed_inputs_ask_for_a_build_of_the_roles_they_reach() {
    if run_in_subprocess() {
        return;
    }
    let project = tempfile::tempdir().unwrap();
    let client = fixture_build(project.path(), "parallel = false");
    let server = role_build(project.path(), RuntimeRole::Server);
    publish_distinct(&client, "client");
    let built = publish_distinct(&server, "server");
    drop((client, server));
    let manifest = ProjectManifest::load(project.path()).unwrap();
    assert_ne!(
        ProjectPlayImage::fingerprint(&manifest).unwrap(),
        ProjectPlayImage::server_fingerprint(&manifest).unwrap()
    );

    // A server plays no sound, so the client alone links an audio backend.
    write_project(project.path(), "parallel = false\naudio_pulseaudio = true");
    let stale = load_for_play(project.path()).unwrap_err();
    assert!(
        matches!(
            stale,
            PlayImageError::InputsChanged {
                role: RuntimeRole::Client
            }
        ),
        "{stale}"
    );
    assert!(stale.to_string().contains("project Play client image"), "{stale}");
    assert_eq!(
        load_server_for_play(project.path()).unwrap().executable,
        built.executable
    );

    write_project(project.path(), "async_loading = false");
    let stale = load_server_for_play(project.path()).unwrap_err();
    assert!(
        matches!(
            stale,
            PlayImageError::InputsChanged {
                role: RuntimeRole::Server
            }
        ),
        "{stale}"
    );
    assert!(stale.to_string().contains("project Play server image"), "{stale}");
    let rebuilt = publish_distinct(&role_build(project.path(), RuntimeRole::Server), "rebuilt");
    assert_eq!(
        load_server_for_play(project.path()).unwrap().executable,
        rebuilt.executable
    );
    assert!(matches!(
        load_for_play(project.path()),
        Err(PlayImageError::InputsChanged {
            role: RuntimeRole::Client
        })
    ));
}

#[test]
fn a_server_receipt_cannot_name_the_client_image() {
    if run_in_subprocess() {
        return;
    }
    let (temp, client) = fixture();
    let server = role_build(temp.path(), RuntimeRole::Server);
    publish_distinct(&server, "server");
    let redirected = PlayImageReceipt {
        image: publish_distinct(&client, "client"),
        input_fingerprint: server.inputs.fingerprint().unwrap(),
    };
    std::fs::write(
        server.root.join("current.json"),
        serde_json::to_vec(&redirected).unwrap(),
    )
    .unwrap();

    let refused = load_server_for_play(temp.path()).unwrap_err();
    assert!(
        matches!(
            refused,
            PlayImageError::MissingOrForeign {
                role: RuntimeRole::Server
            }
        ),
        "{refused}"
    );
    assert!(refused.to_string().contains("project Play server image"), "{refused}");
}

#[test]
fn a_build_waits_only_for_a_build_of_its_own_role() {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().canonicalize().unwrap();
    let lock = |role, mode, tests, wait| {
        lock_build(
            &project,
            role,
            mode,
            tests,
            Some(Instant::now() + Duration::from_millis(wait)),
            &|| false,
        )
    };
    let play = ScriptImageMode::Play;
    let (client, _client_lock) = lock(RuntimeRole::Client, play, ProjectTestImage::None, 5_000).unwrap();
    let (server, _server_lock) = lock(RuntimeRole::Server, play, ProjectTestImage::None, 5_000).unwrap();
    assert_eq!(client, image_root(&project));
    assert_eq!(server, client.join("server"));
    for (role, name) in [(RuntimeRole::Client, "client"), (RuntimeRole::Server, "server")] {
        let waited = lock(role, play, ProjectTestImage::None, 40).unwrap_err();
        assert_process_error(&waited, acacia_process_supervisor::ProcessRunErrorKind::Deadline);
        assert!(
            waited.to_string().contains(&format!("lock project Play {name} build")),
            "{waited}"
        );
    }
    let (tests, _tests_lock) = lock(RuntimeRole::Server, play, ProjectTestImage::App, 5_000).unwrap();
    assert_eq!(tests, server.join("tests"));

    let inspection = [RuntimeRole::Client, RuntimeRole::Server].map(|role| {
        lock(role, ScriptImageMode::Inspection, ProjectTestImage::None, 5_000)
            .unwrap()
            .0
    });
    assert_eq!(inspection[0], inspection[1]);
}

/// Run the test with a Cargo that logs each build and copies the program beside
/// it to the output path instead of compiling one. A plugin library, whose
/// build starts with its target directory, is an empty file.
fn run_with_fake_cargo() -> bool {
    run_in_subprocess_with(|directory, command| {
        command
            .env(REAL_CARGO, std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
            .env("CARGO", directory.join("fake-cargo"));
    })
}

struct FakeCargo {
    program: PathBuf,
    log: PathBuf,
}

impl FakeCargo {
    fn write() -> Self {
        let cargo = PathBuf::from(std::env::var_os("CARGO").unwrap());
        let fake = Self {
            program: cargo.with_file_name("program"),
            log: cargo.with_file_name("log"),
        };
        write_script(
            &cargo,
            &format!(
                r#"[ "$1" = build ] || exec "${REAL_CARGO}" "$@"
if [ "$2" = --target-dir ]; then
    printf '%s library %s\n' "${{ACACIA_SERVER:-client}}" "$3" >> {log:?}
    mkdir -p "$3/debug"
    : > "$3/debug/{library}"
    exit 0
fi
printf '%s %s %s\n' "${{ACACIA_SERVER:-client}}" "$3" "$5" >> {log:?}
[ -f {program:?} ] || {{ echo 'no program to build' >&2; exit 1; }}
mkdir -p "$5/debug"
cp {program:?} "$5/debug/$7""#,
                library = acacia_dylib::dylib_filename("sample"),
                log = fake.log,
                program = fake.program,
            ),
        );
        fake
    }

    fn compiles(&self, emission: &str) {
        write_script(
            &self.program,
            &format!(
                "if [ \"$1\" = --emit-editor-declarations ]; then printf '%s' '{{}}' > \"$2\"; exit 0; fi\n{emission}"
            ),
        );
    }
}

fn write_script(path: &Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn written_project(switches: &str) -> (tempfile::TempDir, ProjectManifest) {
    let project = tempfile::tempdir().unwrap();
    write_project(project.path(), switches);
    crate::cargo_workspace::write_default(project.path(), &[]).unwrap();
    let manifest = ProjectManifest::load(project.path()).unwrap();
    (project, manifest)
}

#[test]
fn each_role_is_built_from_its_own_sources_into_its_own_output() {
    if run_with_fake_cargo() {
        return;
    }
    let cargo = FakeCargo::write();
    cargo.compiles(&manifest_emission());
    let (project, manifest) = written_project("parallel = false");

    let build = |role: RuntimeRole| build_runtime_plugins(project.path(), &manifest, role, &|| false).unwrap();
    let client = build(RuntimeRole::Client);
    let server = build(RuntimeRole::Server);

    assert_eq!(client, [load_for_play(project.path()).unwrap().executable]);
    assert_eq!(server, [load_server_for_play(project.path()).unwrap().executable]);
    let root = image_root(&project.path().canonicalize().unwrap());
    let line = |role: &str, root: &Path| {
        format!(
            "{role} {} {}\n",
            root.join("source/Cargo.toml").display(),
            root.join("target").display()
        )
    };
    assert_eq!(
        std::fs::read_to_string(&cargo.log).unwrap(),
        line("client", &root) + &line("1", &root.join("server"))
    );
}

/// Play runs the libraries and the image of one role, so its build makes both
/// for that role. The editor loads its own copy of a plugin from a client's
/// build, which a server's leaves alone.
#[test]
fn a_server_build_makes_the_servers_libraries_and_image_and_no_editor_plugin() {
    if run_with_fake_cargo() {
        return;
    }
    let cargo = FakeCargo::write();
    cargo.compiles(&manifest_emission());
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    write_project(
        &root,
        "[native_plugins]\nsample = { path = \"plugins/sample\", importers = false, editor = true }\n",
    );
    crate::cargo_workspace::write_default(&root, &["plugins/*"]).unwrap();
    let plugin = root.join("plugins/sample");
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::write(
        plugin.join("Cargo.toml"),
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[lib]\ncrate-type = [\"cdylib\"]\n",
    )
    .unwrap();
    std::fs::write(plugin.join("src/lib.rs"), "").unwrap();
    let manifest = ProjectManifest::load(&root).unwrap();

    let artifacts = build_runtime_plugins(&root, &manifest, RuntimeRole::Server, &|| false).unwrap();

    let plugins =
        crate::native_plugins::resolve_host_native_plugins(&root, &manifest, RuntimeRole::Server, None, &|| false)
            .unwrap();
    assert_eq!(
        artifacts,
        [plugins[0].dylib_path(), load_server_for_play(&root).unwrap().executable]
    );
    let image = image_root(&root).join("server");
    assert_eq!(
        std::fs::read_to_string(&cargo.log).unwrap(),
        format!(
            "1 library {}\n1 {} {}\n",
            root.join("target/acacia-server").display(),
            image.join("source/Cargo.toml").display(),
            image.join("target").display()
        )
    );
    assert!(!crate::native_plugins::editor_native::pointer(&root).exists());
}

#[test]
fn a_project_without_scripts_gets_a_server_image_and_no_client_image() {
    if run_with_fake_cargo() {
        return;
    }
    let cargo = FakeCargo::write();
    cargo.compiles(&manifest_emission());
    let (project, manifest) = written_project("");

    let build = |role: RuntimeRole| build_runtime_plugins(project.path(), &manifest, role, &|| false).unwrap();
    assert!(build(RuntimeRole::Client).is_empty());
    let server = build(RuntimeRole::Server);

    assert_eq!(server, [load_server_for_play(project.path()).unwrap().executable]);
    assert!(
        !image_root(&project.path().canonicalize().unwrap())
            .join("current.json")
            .exists()
    );
}

#[test]
fn a_failed_build_names_its_role_and_publishes_nothing() {
    if run_with_fake_cargo() {
        return;
    }
    let cargo = FakeCargo::write();
    let (project, manifest) = written_project("parallel = false");
    let build = |role: RuntimeRole, should_cancel: &(dyn Fn() -> bool + Send + Sync)| {
        build_runtime_plugins(project.path(), &manifest, role, should_cancel)
    };
    let root = image_root(&project.path().canonicalize().unwrap());
    let roles = [
        (RuntimeRole::Client, "project-play-client"),
        (RuntimeRole::Server, "project-play-server"),
    ];

    for (role, label) in roles {
        // Canceled once the plugins are resolved, ahead of the image build.
        let asked = AtomicUsize::new(0);
        let canceled = build(role, &|| asked.fetch_add(1, Ordering::Relaxed) > 0).unwrap_err();
        assert!(
            matches!(&canceled, NativePluginError::BuildCancelled { plugin } if plugin == label),
            "{canceled}"
        );
    }
    assert!(!root.exists(), "a canceled build must not write its folder");

    for (role, label) in roles {
        let failed = build(role, &|| false).unwrap_err();
        assert!(
            matches!(&failed, NativePluginError::BuildFailed { plugin, message }
                if plugin == label && message == "no program to build"),
            "{failed}"
        );
    }
    cargo.compiles("exit 2");
    for (role, label) in roles {
        let failed = build(role, &|| false).unwrap_err();
        assert!(
            matches!(&failed, NativePluginError::BuildFailed { plugin, message }
                if plugin == label && message.contains("metadata failed")),
            "{failed}"
        );
    }
    for folder in [root.clone(), root.join("server")] {
        assert!(!folder.join("current.json").exists());
    }
}

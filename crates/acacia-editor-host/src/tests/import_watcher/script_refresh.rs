use super::*;

#[test]
fn a_plugin_in_the_editor_is_watched_without_rust_scripts() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::write(
        root.join("acacia.toml"),
        "[project]\nname = \"watch\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\nopted = { path = \"plugins/opted\", importers = false, editor = true }\nother = { path = \"plugins/other\", importers = false }\n",
    )
    .unwrap();
    for file in [
        "plugins/opted/Cargo.toml",
        "plugins/opted/src/lib.rs",
        "plugins/opted/native/glue.c",
        "plugins/opted/native/glue.h",
        "plugins/opted/native/glue.m",
        "plugins/opted/native/glue.mm",
        "plugins/opted/native/bridge.swift",
        "plugins/opted/notes.txt",
        "plugins/other/src/lib.rs",
    ] {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }

    let sources = script_sources(root).unwrap();

    let mut watched: Vec<_> = sources
        .iter()
        .filter(|(_, stamp)| stamp.native)
        .map(|(path, _)| path.strip_prefix(root).unwrap().to_path_buf())
        .collect();
    watched.sort();
    assert_eq!(
        watched,
        [
            "plugins/opted/Cargo.toml",
            "plugins/opted/native/bridge.swift",
            "plugins/opted/native/glue.c",
            "plugins/opted/native/glue.h",
            "plugins/opted/native/glue.m",
            "plugins/opted/native/glue.mm",
            "plugins/opted/src/lib.rs",
        ]
        .map(PathBuf::from)
    );
}

const EDITOR_MANIFEST: &str = "[project]\nname = \"watch\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\nopted = { path = \"plugins/opted\", importers = false, editor = true }\n";

fn editor_project(manifest: &str) -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("acacia.toml"), manifest).unwrap();
    let source = temp.path().join("plugins/opted/src/lib.rs");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, "").unwrap();
    std::fs::write(temp.path().join("plugins/opted/Cargo.toml"), "").unwrap();
    temp
}

fn touch(path: &Path, modified: SystemTime) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
}

/// Publish the image a build for `declared` plugins would leave, with every
/// watched source an hour older than it.
fn publish_image(project: &Path, declared: &[&str]) {
    let canonical = project.canonicalize().unwrap();
    let declared: Vec<_> = declared
        .iter()
        .map(|key| {
            serde_json::json!({
                "kind": "crate",
                "key": key,
                "path": canonical.join("plugins").join(key),
                "features": { "default-features": true, "features": [] },
            })
        })
        .collect();
    let pointer = acacia_project::native_plugins::editor_native::pointer(project);
    std::fs::create_dir_all(pointer.parent().unwrap()).unwrap();
    std::fs::write(
        &pointer,
        serde_json::json!({ "plugins": [], "project": canonical, "declared": declared }).to_string(),
    )
    .unwrap();
    let earlier = SystemTime::now() - Duration::from_secs(3600);
    for file in ["plugins/opted/src/lib.rs", "plugins/opted/Cargo.toml"] {
        touch(&project.join(file), earlier);
    }
}

fn outdated(project: &Path) -> bool {
    editor_image_outdated(project, &script_sources(project).unwrap())
}

#[test]
fn an_editor_image_never_built_is_outdated() {
    let project = editor_project(EDITOR_MANIFEST);

    assert!(outdated(project.path()));
}

#[test]
fn an_editor_image_newer_than_its_sources_is_current() {
    let project = editor_project(EDITOR_MANIFEST);
    publish_image(project.path(), &["opted"]);

    assert!(!outdated(project.path()));
}

#[test]
fn a_source_edited_after_the_editor_image_outdates_it() {
    let project = editor_project(EDITOR_MANIFEST);
    publish_image(project.path(), &["opted"]);
    touch(
        &project.path().join("plugins/opted/src/lib.rs"),
        SystemTime::now() + Duration::from_secs(60),
    );

    assert!(outdated(project.path()));
}

#[test]
fn an_editor_image_of_other_plugins_is_outdated() {
    let project = editor_project(EDITOR_MANIFEST);
    publish_image(project.path(), &[]);

    assert!(outdated(project.path()));
}

#[test]
fn a_project_without_editor_plugins_has_no_image_to_build() {
    let project = editor_project(&EDITOR_MANIFEST.replace(", editor = true", ""));

    assert!(!outdated(project.path()));
}

#[test]
fn a_built_library_in_the_editor_is_watched() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let library = |key: &str| format!("plugins/{key}/{}", acacia_dylib::dylib_filename(key));
    std::fs::write(
        root.join("acacia.toml"),
        format!(
            "[project]\nname = \"watch\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\nopted = {{ importers = false, editor = true, library = {{ {TARGET_TRIPLE} = \"{}\" }} }}\nother = {{ importers = false, library = {{ {TARGET_TRIPLE} = \"{}\" }} }}\n",
            library("opted"),
            library("other"),
        ),
    )
    .unwrap();
    for key in ["opted", "other"] {
        let path = root.join(library(key));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "built").unwrap();
    }

    let before = script_sources(root).unwrap();
    let watched: Vec<_> = before
        .iter()
        .filter(|(_, stamp)| stamp.native)
        .map(|(path, _)| path.strip_prefix(root).unwrap().to_path_buf())
        .collect();
    assert_eq!(watched, [PathBuf::from(library("opted"))]);

    std::fs::write(root.join(library("opted")), "built again").unwrap();
    assert!(native_sources_changed(&before, &script_sources(root).unwrap()));
}

#[test]
fn the_sources_are_next_due_one_scan_interval_after_they_were_last_read() {
    crate::initialize_editor_registry();
    let session = EditorSession::new();
    let mut refresh = ScriptRefresh::new(&session);
    let start = Instant::now();
    assert_eq!(refresh.due(start), start, "sources never read are due at once");

    refresh.observe(&session, start);
    assert_eq!(refresh.due(start), start + SCAN_INTERVAL);

    let early = start + SCAN_INTERVAL / 2;
    refresh.observe(&session, early);
    assert_eq!(
        refresh.due(early),
        start + SCAN_INTERVAL,
        "a look before the interval has passed reads nothing"
    );

    let late = start + SCAN_INTERVAL;
    refresh.observe(&session, late);
    assert_eq!(refresh.due(late), late + SCAN_INTERVAL);
}

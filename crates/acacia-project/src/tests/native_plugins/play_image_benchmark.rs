use super::*;

fn fixture(destination: &Path) {
    let mut fixtures = BTreeMap::new();
    for name in ["first", "second"] {
        for relative in project_files(name) {
            let relative = PathBuf::from(name).join(relative);
            let path = destination.join("projects").join(&relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let text = if relative.ends_with("scripts/Cargo.toml") {
                "[dependencies]\nacacia = { path = '../../../engine/crates/acacia', default-features = false, \
                 features = ['std'] }"
            } else {
                "prepared project input"
            };
            fs::write(&path, text).unwrap();
            fixtures.insert(relative, hash_file(&path).unwrap().to_string());
        }
    }
    let prepared = Prepared {
        version: VERSION,
        engine: EngineSource {
            root: PathBuf::from("engine"),
            identity: acacia_engine_identity::EngineBuildIdentity::new("0.1.0".into(), "1".repeat(40), false).unwrap(),
        },
        sources: BTreeMap::from([(PathBuf::from("Cargo.toml"), "recorded-source-hash".into())]),
        fixtures,
    };
    fs::write(
        destination.join("manifest.json"),
        serde_json::to_vec(&prepared).unwrap(),
    )
    .unwrap();
}

#[test]
fn retained_projects_load_and_copy_without_the_preparation_build_directory() {
    let destination = tempfile::tempdir().unwrap();
    fixture(destination.path());
    let prepared = Prepared::load(destination.path()).unwrap();
    let home = tempfile::tempdir().unwrap();
    let projects = prepared.copy_projects(destination.path(), home.path());
    for (name, project) in ["first", "second"].into_iter().zip(projects) {
        for relative in project_files(name) {
            if relative == "scripts/Cargo.toml" {
                let manifest: toml::Value =
                    toml::from_str(&fs::read_to_string(project.join(relative)).unwrap()).unwrap();
                assert_eq!(
                    manifest["dependencies"]["acacia"]["path"].as_str().unwrap(),
                    prepared.engine.root.join("crates/acacia").to_str().unwrap()
                );
            } else {
                assert_eq!(
                    fs::read_to_string(project.join(relative)).unwrap(),
                    "prepared project input"
                );
            }
        }
    }
    assert!(!prepared.engine.root.exists());
    assert_eq!(
        prepared.source_digest(),
        Prepared::load(destination.path()).unwrap().source_digest()
    );
}

#[test]
fn unsupported_preparation_manifest_version_is_rejected() {
    let destination = tempfile::tempdir().unwrap();
    fixture(destination.path());
    let path = destination.path().join("manifest.json");
    let mut prepared: Prepared = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    prepared.version = VERSION + 1;
    fs::write(&path, serde_json::to_vec(&prepared).unwrap()).unwrap();
    assert!(matches!(
        Prepared::load(destination.path()),
        Err(PlayImageBenchmarkError::InvalidManifest)
    ));
}

#[test]
fn changed_prepared_script_is_rejected_before_a_build() {
    let destination = tempfile::tempdir().unwrap();
    fixture(destination.path());
    fs::write(destination.path().join("projects/second/scripts/src/lib.rs"), "changed").unwrap();
    assert!(matches!(
        Prepared::load(destination.path()),
        Err(PlayImageBenchmarkError::PreparedProjectChanged { .. })
    ));
}

#[test]
fn manifest_cannot_substitute_a_project_path() {
    let destination = tempfile::tempdir().unwrap();
    fixture(destination.path());
    let mut prepared = Prepared::load(destination.path()).unwrap();
    let hash = prepared.fixtures.remove(Path::new("first/Cargo.toml")).unwrap();
    prepared.fixtures.insert(PathBuf::from("../Cargo.toml"), hash);
    prepared.engine.root = PathBuf::from("engine");
    fs::write(
        destination.path().join("manifest.json"),
        serde_json::to_vec(&prepared).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        Prepared::load(destination.path()),
        Err(PlayImageBenchmarkError::MissingPreparedFile { .. })
    ));
}

#[test]
fn prepared_fixture_relocates_without_its_original_directory() {
    let original = tempfile::tempdir().unwrap();
    fixture(original.path());
    let old = Prepared::load(original.path()).unwrap();
    let parent = tempfile::tempdir().unwrap();
    let moved = parent.path().join("moved");
    fs::rename(original.path(), &moved).unwrap();
    let relocated = Prepared::load(&moved).unwrap();
    assert_eq!(old.source_digest(), relocated.source_digest());
    assert_eq!(relocated.engine.root, moved.canonicalize().unwrap().join("engine"));
    let runtime = tempfile::tempdir().unwrap();
    for project in relocated.copy_projects(&moved, runtime.path()) {
        let manifest: toml::Value =
            toml::from_str(&fs::read_to_string(project.join("scripts/Cargo.toml")).unwrap()).unwrap();
        assert_eq!(
            manifest["dependencies"]["acacia"]["path"].as_str().unwrap(),
            relocated.engine.root.join("crates/acacia").to_str().unwrap()
        );
    }
}

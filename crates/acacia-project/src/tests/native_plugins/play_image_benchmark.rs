use super::*;

fn fixture(destination: &Path) {
    let mut fixtures = BTreeMap::new();
    for name in ["first", "second"] {
        for relative in FILES {
            let relative = PathBuf::from(name).join(relative);
            let path = destination.join("projects").join(&relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "prepared project input").unwrap();
            fixtures.insert(relative, hash_file(&path).unwrap().to_string());
        }
    }
    let prepared = Prepared {
        version: 1,
        engine: EngineSource {
            root: destination.join("no-longer-present-engine"),
            identity: acacia_engine_identity::EngineBuildIdentity::new(
                "0.1.0".into(),
                "1".repeat(40),
                false,
            )
            .unwrap(),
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
    for project in projects {
        for relative in FILES {
            assert_eq!(
                fs::read_to_string(project.join(relative)).unwrap(),
                "prepared project input"
            );
        }
    }
    assert!(!prepared.engine.root.exists());
    assert_eq!(
        prepared.source_digest(),
        Prepared::load(destination.path()).unwrap().source_digest()
    );
}

#[test]
fn changed_prepared_script_is_rejected_before_a_build() {
    let destination = tempfile::tempdir().unwrap();
    fixture(destination.path());
    fs::write(
        destination
            .path()
            .join("projects/second/scripts/src/lib.rs"),
        "changed",
    )
    .unwrap();
    assert!(
        Prepared::load(destination.path())
            .err()
            .unwrap()
            .contains("prepared project changed")
    );
}

#[test]
fn manifest_cannot_substitute_a_project_path() {
    let destination = tempfile::tempdir().unwrap();
    fixture(destination.path());
    let mut prepared = Prepared::load(destination.path()).unwrap();
    let hash = prepared
        .fixtures
        .remove(Path::new("first/Cargo.toml"))
        .unwrap();
    prepared
        .fixtures
        .insert(PathBuf::from("../Cargo.toml"), hash);
    fs::write(
        destination.path().join("manifest.json"),
        serde_json::to_vec(&prepared).unwrap(),
    )
    .unwrap();
    assert!(
        Prepared::load(destination.path())
            .err()
            .unwrap()
            .contains("missing prepared project file")
    );
}

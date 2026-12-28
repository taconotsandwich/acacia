use super::*;

fn with_engine_packages(toml: &str) -> String {
    format!(
        r#"{toml}
[engine.packages]
enabled = []
"#
    )
}

fn parse_test_manifest(toml: &str) -> ProjectManifest {
    ProjectManifest::from_toml(&with_engine_packages(toml)).unwrap()
}

#[test]
fn project_names_require_lowercase_kebab_case() {
    for name in ["project-name", "game", "3d-game", "level-42"] {
        let manifest = ProjectManifest::from_toml_named(&with_engine_packages(""), name).unwrap();
        assert_eq!(manifest.project.name, name);
    }
    for name in ["", "Game", "my game", "my_game", "-game", "game-", "my--game", "über"] {
        let input = with_engine_packages("");
        assert!(
            matches!(
                ProjectManifest::from_toml_named(&input, name),
                Err(ManifestError::InvalidProjectName(_))
            ),
            "accepted invalid project name {name:?}"
        );
    }
    // [project].name is dropped from TOML and rejected as an unknown field.
    let legacy_name = with_engine_packages("[project]\nname = \"my-game\"\n");
    assert!(
        matches!(ProjectManifest::from_toml(&legacy_name), Err(ManifestError::Parse(_))),
        "[project].name must be rejected in TOML"
    );
}

#[test]
fn parse_minimal_manifest() {
    let toml = r#"
[engine]
version = "0.1.0"
"#;
    let manifest = parse_test_manifest(toml);
    assert_eq!(manifest.engine.version, "0.1.0");
    assert_eq!(manifest.project.name, "untitled");
    assert_eq!(manifest.scripting.runtime, None);
}

#[test]
fn parse_full_manifest() {
    let toml = r#"
[project]
version = "1.0.0"

[engine]
version = "0.3.0"

[build]
startup_world = "assets/worlds/main.acacia"

[scripting]
runtime = "nativeaot"
entry_assembly = "GameAssembly"
"#;
    let manifest = ProjectManifest::from_toml_named(&with_engine_packages(toml), "my-game").unwrap();
    assert_eq!(manifest.project.name, "my-game");
    assert_eq!(manifest.project.version, "1.0.0");
    assert_eq!(manifest.engine.version, "0.3.0");
    assert_eq!(
        manifest.build.startup_world.as_deref(),
        Some("assets/worlds/main.acacia")
    );
    assert_eq!(manifest.scripting.runtime.as_deref(), Some("nativeaot"));
    assert_eq!(manifest.scripting.entry_assembly.as_deref(), Some("GameAssembly"));
}

#[test]
fn settings_sections_are_rejected_in_manifest() {
    for section in ["audio", "editor", "persistence"] {
        let input = format!("[{section}]\nvalue = true\n");
        assert!(ProjectManifest::from_toml(&with_engine_packages(&input)).is_err());
    }
}

#[test]
fn missing_engine_packages_returns_error() {
    let result = ProjectManifest::from_toml("");
    assert!(matches!(result.unwrap_err(), ManifestError::MissingEnginePackages));
}

#[test]
fn malformed_toml_returns_error() {
    let result = ProjectManifest::from_toml("[invalid toml }{");
    assert!(result.is_err());
}

#[test]
fn load_missing_file_returns_not_found() {
    let result = ProjectManifest::load(Path::new("/nonexistent/project"));
    assert!(matches!(result.unwrap_err(), ManifestError::NotFound(_)));
}

#[test]
fn load_from_temp_dir() {
    let dir = tempfile::tempdir().unwrap();
    let manifest_path = dir.path().join("test-project.acaprj");
    std::fs::write(
        &manifest_path,
        r#"
[engine]
version = "0.1.0"

[engine.packages]
enabled = []
"#,
    )
    .unwrap();

    let manifest = ProjectManifest::load(dir.path()).unwrap();
    assert_eq!(manifest.project.name, "test-project");
}

#[test]
fn find_project_manifest_handles_none_one_two_dotfiles_dirs_and_legacy_acacia_toml() {
    let temp = tempfile::tempdir().unwrap();

    // None -> NotFound
    let empty = temp.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    assert!(matches!(find_project_manifest(&empty), Err(ManifestError::NotFound(_))));

    // Dotfile and directory named *.acaprj are ignored -> still NotFound
    std::fs::write(empty.join(".hidden.acaprj"), "").unwrap();
    std::fs::write(empty.join(".acaprj"), "").unwrap();
    std::fs::create_dir(empty.join("dir.acaprj")).unwrap();
    assert!(matches!(find_project_manifest(&empty), Err(ManifestError::NotFound(_))));

    // Legacy acacia.toml with no .acaprj -> LegacyManifestFound (never reads acacia.toml)
    let legacy = temp.path().join("legacy");
    std::fs::create_dir(&legacy).unwrap();
    std::fs::write(legacy.join("acacia.toml"), "not even valid toml [[[").unwrap();
    let err = find_project_manifest(&legacy).unwrap_err();
    assert!(
        matches!(err, ManifestError::LegacyManifestFound { .. }),
        "expected LegacyManifestFound: {err}"
    );
    assert!(err.to_string().contains("acacia.toml") && err.to_string().contains(".acaprj"));

    // One valid manifest -> Ok (ignoring dotfile and dir beside it)
    let one = temp.path().join("one");
    std::fs::create_dir(&one).unwrap();
    std::fs::write(one.join(".hidden.acaprj"), "").unwrap();
    std::fs::create_dir(one.join("folder.acaprj")).unwrap();
    let expected = one.join("my-game.acaprj");
    std::fs::write(&expected, "[engine.packages]\nenabled = []\n").unwrap();
    assert_eq!(find_project_manifest(&one).unwrap(), expected);
    assert_eq!(ProjectManifest::load(&one).unwrap().project.name, "my-game");

    // Invalid stem -> InvalidProjectName
    let bad_stem = temp.path().join("bad-stem");
    std::fs::create_dir(&bad_stem).unwrap();
    std::fs::write(bad_stem.join("My_Game.acaprj"), "[engine.packages]\nenabled = []\n").unwrap();
    assert!(matches!(
        ProjectManifest::load(&bad_stem),
        Err(ManifestError::InvalidProjectName(_))
    ));

    // Two manifests -> MultipleManifests
    let two = temp.path().join("two");
    std::fs::create_dir(&two).unwrap();
    std::fs::write(two.join("alpha.acaprj"), "").unwrap();
    std::fs::write(two.join("beta.acaprj"), "").unwrap();
    let err = find_project_manifest(&two).unwrap_err();
    assert!(
        matches!(
            err,
            ManifestError::MultipleManifests { ref manifests, .. }
                if manifests == &["alpha.acaprj", "beta.acaprj"]
        ),
        "expected MultipleManifests: {err}"
    );
}

#[test]
fn normalize_project_dir_input_strips_acaprj_file_name() {
    assert_eq!(
        normalize_project_dir_input(Path::new("/projects/demo/my-game.acaprj")).unwrap(),
        PathBuf::from("/projects/demo")
    );
    assert_eq!(
        normalize_project_dir_input(Path::new("my-game.acaprj")),
        Err(ProjectPathError::Invalid)
    );
    assert_eq!(normalize_project_dir_input(Path::new("")), Err(ProjectPathError::Empty));
}

#[test]
fn parse_empty_assets_uses_defaults() {
    let toml = r#"
[assets]
"#;
    let manifest = parse_test_manifest(toml);
    assert_eq!(manifest.assets.memory.budget_mb, 0);
    assert_eq!(manifest.assets.memory.unreferenced_pool_mb, 256);
    assert!(manifest.assets.keys.is_empty());
    assert!(manifest.assets.labels.is_empty());
    assert!(manifest.assets.content_groups.is_empty());
}

#[test]
fn parse_full_assets_config() {
    let toml = r#"
[assets.memory]
budget_mb = 1024
unreferenced_pool_mb = 128

[assets.keys]
player = "a1a2a3a4-b1b2-c1c2-d1d2-e1e2e3e4e5e6"

[assets.labels]
ui = ["a1a2a3a4-b1b2-c1c2-d1d2-e1e2e3e4e5e6"]

[assets.content_groups.core]
labels = ["ui", "common"]
always_loaded = true
compression = "lz4"
"#;
    let manifest = parse_test_manifest(toml);
    assert_eq!(manifest.assets.memory.budget_mb, 1024);
    assert_eq!(manifest.assets.memory.unreferenced_pool_mb, 128);
    assert_eq!(manifest.assets.keys.len(), 1);
    assert!(manifest.assets.keys.contains_key("player"));
    assert_eq!(manifest.assets.labels.len(), 1);
    assert_eq!(manifest.assets.labels["ui"].len(), 1);
    let group = &manifest.assets.content_groups["core"];
    assert_eq!(group.labels, vec!["ui", "common"]);
    assert!(group.always_loaded);
    assert_eq!(group.compression, "lz4");
}

#[test]
fn parse_assets_with_content_groups() {
    let toml = r#"
[assets.content_groups.level1]
labels = ["outdoor", "forest"]
always_loaded = false
compression = "zstd"

[assets.content_groups.level2]
labels = ["indoor", "castle"]
always_loaded = false
compression = "lz4"

[assets.content_groups.shared]
labels = ["common"]
always_loaded = true
compression = ""
"#;
    let manifest = parse_test_manifest(toml);
    assert_eq!(manifest.assets.content_groups.len(), 3);

    let level1 = &manifest.assets.content_groups["level1"];
    assert_eq!(level1.labels, vec!["outdoor", "forest"]);
    assert!(!level1.always_loaded);
    assert_eq!(level1.compression, "zstd");

    let level2 = &manifest.assets.content_groups["level2"];
    assert_eq!(level2.labels, vec!["indoor", "castle"]);
    assert!(!level2.always_loaded);
    assert_eq!(level2.compression, "lz4");

    let shared = &manifest.assets.content_groups["shared"];
    assert_eq!(shared.labels, vec!["common"]);
    assert!(shared.always_loaded);
    assert_eq!(shared.compression, "");
}

#[test]
fn parse_assets_keys_and_labels() {
    let id_a = "11111111-2222-3333-4444-555555555555";
    let id_b = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
    let id_c = "12345678-1234-1234-1234-123456789abc";

    let toml = format!(
        r#"
[assets.keys]
player_model = "{id_a}"
enemy_model = "{id_b}"

[assets.labels]
characters = ["{id_a}", "{id_b}"]
world = ["{id_c}"]
"#
    );
    let manifest = parse_test_manifest(&toml);
    assert_eq!(manifest.assets.keys.len(), 2);
    assert!(manifest.assets.keys.contains_key("player_model"));
    assert!(manifest.assets.keys.contains_key("enemy_model"));

    assert_eq!(manifest.assets.labels.len(), 2);
    assert_eq!(manifest.assets.labels["characters"].len(), 2);
    assert_eq!(manifest.assets.labels["world"].len(), 1);

    let expected_a = AssetId::from_uuid(uuid::Uuid::parse_str(id_a).unwrap());
    assert_eq!(manifest.assets.keys["player_model"], expected_a);
}

#[test]
fn parse_native_plugins() {
    let toml = r#"
[project]
version = "0.1.0"

[engine]
version = "0.1.0"

[build]
startup_world = "main.acacia"

[scripting]
runtime = "coreclr"
entry_assembly = "Acacia"

[native_plugins]
pathfinding = { path = "plugins/pathfinding", importers = true }
noise = { path = "plugins/noise", importers = false, editor = true }
"#;
    let manifest = parse_test_manifest(toml);
    assert_eq!(manifest.native_plugins.len(), 2);
    assert_eq!(
        manifest.native_plugins["pathfinding"].crate_path(),
        Some("plugins/pathfinding")
    );
    assert!(manifest.native_plugins["pathfinding"].importers);
    assert!(!manifest.native_plugins["pathfinding"].editor);
    assert_eq!(manifest.native_plugins["noise"].crate_path(), Some("plugins/noise"));
    assert!(!manifest.native_plugins["noise"].importers);
    assert!(manifest.native_plugins["noise"].editor);
}

#[test]
fn parse_absent_native_plugins_defaults_to_empty() {
    let toml = r#"
[project]
version = "0.1.0"

[engine]
version = "0.1.0"
"#;
    let manifest = parse_test_manifest(toml);
    assert!(manifest.native_plugins.is_empty());
}

#[test]
fn package_dependency_fields_parse() {
    let toml = r#"
[project]
version = "0.1.0"

[packages]
pixel-fx = { git = "https://example.com/pixel-fx", tag = "v1.0.0" }
"#;
    let manifest = parse_test_manifest(toml);
    assert_eq!(
        manifest.packages["pixel-fx"].git.as_deref(),
        Some("https://example.com/pixel-fx")
    );
    assert_eq!(manifest.packages["pixel-fx"].tag.as_deref(), Some("v1.0.0"));
}

#[test]
fn package_dependency_unknown_field_fails() {
    let toml = r#"
[project]
version = "0.1.0"

[packages]
pixel-fx = { git = "https://example.com/pixel-fx", tage = "v1.0.0" }
"#;
    let result = ProjectManifest::from_toml(&with_engine_packages(toml));
    assert!(result.is_err());
}

#[test]
fn fixed_manifest_sections_reject_unknown_fields() {
    for section in [
        "[project]\nunexpected = true\n",
        "[engine]\nversion = \"0.1.0\"\nunexpected = true\n",
        "[scripting]\nruntime = \"coreclr\"\nunexpected = true\n",
        "[assets]\nunexpected = true\n",
        "[assets.memory]\nbudget_mb = 1\nunexpected = true\n",
        "[assets.content_groups.core]\nlabels = []\nunexpected = true\n",
        "[native_plugins]\nprobe = { path = \"plugins/probe\", importers = false, unexpected = true }\n",
        "[registry]\nurl = \"https://example.invalid\"\nunexpected = true\n",
    ] {
        assert!(
            ProjectManifest::from_toml(&with_engine_packages(section)).is_err(),
            "section unexpectedly accepted: {section}"
        );
    }
}

#[test]
fn fixed_settings_documents_reject_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();

    let persistence = dir.path().join("settings/player/persistence.acaciadata");
    std::fs::create_dir_all(persistence.parent().unwrap()).unwrap();
    std::fs::write(&persistence, "max_save_slots = 3\nunexpected = true\n").unwrap();
    assert!(load_persistence_settings(dir.path()).is_err());
}

#[test]
fn engine_package_dependencies_are_resolved() {
    let toml = r#"
[project]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-ui"]
"#;
    let manifest = ProjectManifest::from_toml(toml).unwrap();
    let resolved = manifest.resolve_engine_packages().unwrap();
    assert!(resolved.contains("acacia-core"));
    assert!(!resolved.contains("acacia-editor"));
    assert!(resolved.contains("acacia-ui"));
    assert!(resolved.contains("acacia-input"));
    assert!(resolved.contains("acacia-rendering"));
    assert!(!resolved.contains("acacia-rendering2d"));
    assert!(!resolved.contains("acacia-rendering3d"));
}

#[test]
fn required_engine_package_cannot_be_listed() {
    let toml = r#"
[project]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-core"]
"#;
    let result = ProjectManifest::from_toml(toml);
    assert!(matches!(
        result.unwrap_err(),
        ManifestError::EnginePackages(EnginePackageError::RequiredListed(_))
    ));
}

#[test]
fn unknown_top_level_table_is_rejected_by_name() {
    let error = ProjectManifest::from_toml(&with_engine_packages("[unexpected]\nenabled = true\n")).unwrap_err();
    assert!(matches!(error, ManifestError::Parse(_)), "{error}");
    assert!(error.to_string().contains("unknown field `unexpected`"), "{error}");
}

#[test]
fn unknown_engine_package_is_rejected() {
    let toml = r#"
[project]
version = "0.1.0"

[engine.packages]
enabled = ["does-not-exist"]
"#;
    let result = ProjectManifest::from_toml(toml);
    assert!(matches!(
        result.unwrap_err(),
        ManifestError::EnginePackages(EnginePackageError::Unknown(_))
    ));
}

#[test]
fn persistence_settings_load_from_player_scope() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings/player/persistence.acaciadata");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
            &path,
            "max_save_slots = 12\nencryption = \"aes-256-gcm\"\nintegrity = \"hmac-sha256\"\nsecret_key_env = \"ACACIA_SAVE_KEY\"\n",
        )
        .unwrap();
    let settings = load_persistence_settings(dir.path()).unwrap();
    assert_eq!(settings.max_save_slots, 12);
    assert_eq!(settings.encryption, "aes-256-gcm");
    assert_eq!(settings.integrity, "hmac-sha256");
    assert_eq!(settings.secret_key_env.as_deref(), Some("ACACIA_SAVE_KEY"));
}

mod action_cache;
mod build;
mod bundle;
mod graphics;
mod import_cache_retry;
mod launch;
mod native_build;
mod native_plugins;
mod play_plans;

#[test]
fn validate_project_directory_reports_manifest_status() {
    let temp = tempfile::tempdir().unwrap();
    let valid_project = temp.path().join("valid");
    std::fs::create_dir(&valid_project).unwrap();
    std::fs::write(valid_project.join("valid.acaprj"), "[engine.packages]\nenabled = []\n").unwrap();
    let manifest_missing = temp.path().join("manifest-missing");
    std::fs::create_dir(&manifest_missing).unwrap();
    let invalid_manifest = temp.path().join("invalid");
    std::fs::create_dir(&invalid_manifest).unwrap();
    std::fs::write(invalid_manifest.join("invalid.acaprj"), "bad = [").unwrap();
    let legacy_manifest = temp.path().join("legacy");
    std::fs::create_dir(&legacy_manifest).unwrap();
    std::fs::write(legacy_manifest.join("acacia.toml"), "[engine.packages]\nenabled = []\n").unwrap();

    assert_eq!(
        validate_project_directory(&valid_project),
        ProjectDirectoryStatus::Valid
    );
    assert_eq!(
        validate_project_directory(&manifest_missing),
        ProjectDirectoryStatus::ManifestMissing
    );
    assert_eq!(
        validate_project_directory(&invalid_manifest),
        ProjectDirectoryStatus::ManifestInvalid
    );
    assert_eq!(
        validate_project_directory(&legacy_manifest),
        ProjectDirectoryStatus::ManifestInvalid
    );
    assert_eq!(
        validate_project_directory(&temp.path().join("missing")),
        ProjectDirectoryStatus::DirectoryMissing
    );
}

#[test]
fn packages_default_to_a_folder_in_the_projects_folder() {
    let home = Path::new("/home/someone");
    assert_eq!(
        default_packages_root(Some(home)),
        home.join("Documents").join("Acacia").join("Packages")
    );
    assert_eq!(
        default_packages_root(None),
        Path::new("Documents/Acacia").join("Packages")
    );
}

#[test]
fn save_name_is_validated_and_defaults_to_project_name() {
    let without =
        ProjectManifest::from_toml_named(&with_engine_packages("[project]\nversion = \"0.1.0\"\n"), "lantern").unwrap();
    assert_eq!(without.project.save_name, None);
    assert_eq!(without.project.effective_save_name(), "lantern");

    let with_save = ProjectManifest::from_toml_named(
        &with_engine_packages("[project]\nsave_name = \"acacia-browser-quest\"\nversion = \"0.1.0\"\n"),
        "browser-quest-remake",
    )
    .unwrap();
    assert_eq!(with_save.project.name, "browser-quest-remake");
    assert_eq!(with_save.project.save_name.as_deref(), Some("acacia-browser-quest"));
    assert_eq!(with_save.project.effective_save_name(), "acacia-browser-quest");

    for invalid in ["", "My Game", "bad_name", "../escape", "Upper"] {
        let err = ProjectManifest::from_toml_named(
            &with_engine_packages(&format!("[project]\nsave_name = \"{invalid}\"\n")),
            "valid-game",
        )
        .unwrap_err();
        assert!(
            matches!(err, ManifestError::InvalidSaveName { .. }),
            "expected InvalidSaveName for {invalid:?}, got {err:?}"
        );
    }
}

#[test]
fn rename_project_writes_save_name_when_absent_preserves_when_present_and_handles_case_only() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("unrelated-folder");
    std::fs::create_dir(&project_dir).unwrap();
    std::fs::write(
        project_dir.join("alpha.acaprj"),
        "[project]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();

    // 1. Rename a project without save_name: writes save_name = "alpha" in the same transaction.
    let first = rename_project(&project_dir, "beta").unwrap();
    assert_eq!(first.old_name, "alpha");
    assert_eq!(first.new_name, "beta");
    assert_eq!(first.save_name, "alpha");
    assert!(first.save_name_written);
    assert!(!project_dir.join("alpha.acaprj").exists());
    assert!(project_dir.join("beta.acaprj").is_file());
    assert!(project_dir.is_dir(), "project folder must never be renamed");
    let loaded = ProjectManifest::load(&project_dir).unwrap();
    assert_eq!(loaded.project.name, "beta");
    assert_eq!(loaded.project.save_name.as_deref(), Some("alpha"));
    assert_eq!(loaded.project.effective_save_name(), "alpha");

    // 2. Second rename with save_name already present: leaves save_name untouched.
    let second = rename_project(&project_dir, "gamma").unwrap();
    assert_eq!(second.old_name, "beta");
    assert_eq!(second.new_name, "gamma");
    assert_eq!(second.save_name, "alpha");
    assert!(!second.save_name_written);
    assert!(!project_dir.join("beta.acaprj").exists());
    assert!(project_dir.join("gamma.acaprj").is_file());
    let loaded = ProjectManifest::load(&project_dir).unwrap();
    assert_eq!(loaded.project.name, "gamma");
    assert_eq!(loaded.project.effective_save_name(), "alpha");

    // 3. Manual rename on disk with save_name present keeps save_name intact.
    std::fs::rename(project_dir.join("gamma.acaprj"), project_dir.join("delta.acaprj")).unwrap();
    let loaded = ProjectManifest::load(&project_dir).unwrap();
    assert_eq!(loaded.project.name, "delta");
    assert_eq!(loaded.project.effective_save_name(), "alpha");

    // 4. Invalid new name is rejected before touching disk.
    assert!(matches!(
        rename_project(&project_dir, "Bad Name"),
        Err(ManifestError::InvalidProjectName(_))
    ));
    assert!(project_dir.join("delta.acaprj").is_file());

    // 5. Case-only rename (Game.acaprj -> game.acaprj) succeeds through two-step temp rename.
    let case_dir = temp.path().join("case-folder");
    std::fs::create_dir(&case_dir).unwrap();
    std::fs::write(case_dir.join("Game.acaprj"), "[engine.packages]\nenabled = []\n").unwrap();
    let renamed_case = rename_project(&case_dir, "game").unwrap();
    assert_eq!(renamed_case.old_name, "Game");
    assert_eq!(renamed_case.new_name, "game");
    assert_eq!(renamed_case.save_name, "game");
    assert!(renamed_case.save_name_written);
    assert!(case_dir.join("game.acaprj").is_file());
    let loaded_case = ProjectManifest::load(&case_dir).unwrap();
    assert_eq!(loaded_case.project.name, "game");
    assert_eq!(loaded_case.project.effective_save_name(), "game");
}

#[test]
fn scaffolded_project_gets_its_own_save_name() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("folder-name");
    crate::scaffold::create_project(
        &dir,
        "my-cool-game",
        crate::scaffold::ScaffoldOptions {
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();
    let manifest = ProjectManifest::load(&dir).unwrap();
    assert_eq!(manifest.project.name, "my-cool-game");
    assert_eq!(manifest.project.save_name.as_deref(), Some("my-cool-game"));
    assert_eq!(manifest.project.effective_save_name(), "my-cool-game");
}

#[test]
fn rename_project_failure_between_steps_keeps_valid_project_with_old_save_name() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    std::fs::create_dir(&project_dir).unwrap();
    std::fs::write(
        project_dir.join("alpha.acaprj"),
        "[project]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    // A directory at the target manifest path makes the final rename step fail
    // after step 1 has atomically written save_name = "alpha" into alpha.acaprj.
    std::fs::create_dir(project_dir.join("beta.acaprj")).unwrap();

    let err = rename_project(&project_dir, "beta").unwrap_err();
    assert!(matches!(err, ManifestError::IO(_)), "expected I/O error, got {err:?}");

    // Every intermediate state remains a valid project with the old save name
    // and leaves no hidden backup or temporary rename files behind.
    let loaded = ProjectManifest::load(&project_dir).unwrap();
    assert_eq!(loaded.project.name, "alpha");
    assert_eq!(loaded.project.save_name.as_deref(), Some("alpha"));
    assert_eq!(loaded.project.effective_save_name(), "alpha");
    let hidden_rename_files: Vec<_> = std::fs::read_dir(&project_dir)
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(".acaprj-rename"))
        .collect();
    assert!(
        hidden_rename_files.is_empty(),
        "no hidden rename files should remain: {hidden_rename_files:?}"
    );
}

#[test]
fn rename_project_refuses_when_package_refresh_journal_is_pending() {
    for journal_name in ["package-refresh", "package-refresh.staging"] {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("project");
        std::fs::create_dir(&project_dir).unwrap();
        std::fs::write(
            project_dir.join("alpha.acaprj"),
            "[project]\nversion = \"0.1.0\"\n\n[engine.packages]\nenabled = []\n",
        )
        .unwrap();
        let journal = acacia_paths::project_cache_dir(&project_dir).join(journal_name);
        std::fs::create_dir_all(&journal).unwrap();

        let err = rename_project(&project_dir, "beta").unwrap_err();
        assert!(
            matches!(err, ManifestError::PendingPackageRefresh { .. }),
            "expected PendingPackageRefresh for {journal_name}, got {err:?}"
        );
        assert!(
            err.to_string().contains("open the project in the editor once"),
            "error should instruct opening the editor: {err}"
        );
        assert!(project_dir.join("alpha.acaprj").is_file());
        assert!(!project_dir.join("beta.acaprj").exists());
    }
}

use std::path::Path;

use crate::manifest::ProjectManifest;
use crate::native_plugins::{NativePluginError, declared_native_plugins};

/// A project of `kind` whose workspace root manifest is `workspace` and whose
/// crates are `crates`, each a directory and its `Cargo.toml` body after
/// `[package]`; `game` is the plugin crate, declared with `plugin` after its
/// path.
fn project(kind: &str, plugin: &str, workspace: &str, crates: &[(&str, &str)]) -> (tempfile::TempDir, ProjectManifest) {
    let project = tempfile::tempdir().unwrap();
    let members = crates
        .iter()
        .map(|(directory, _)| format!("\"{directory}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project.path().join("Cargo.toml"),
        format!("[workspace]\nresolver = \"3\"\nmembers = [{members}]\n{workspace}"),
    )
    .unwrap();
    for (directory, body) in crates {
        let crate_dir = project.path().join(directory);
        std::fs::create_dir_all(&crate_dir).unwrap();
        let name = Path::new(directory).file_name().unwrap().to_str().unwrap();
        std::fs::write(
            crate_dir.join("Cargo.toml"),
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{body}"),
        )
        .unwrap();
    }
    let manifest = ProjectManifest::from_toml(&format!(
        "[project]\nname = \"guarded\"\nkind = \"{kind}\"\n\n[engine]\nversion = \"0.1.0\"\n\n[engine.packages]\n\
         enabled = []\n\n[native_plugins]\ngame = {{ path = \"game\"{plugin} }}\n"
    ))
    .unwrap();
    (project, manifest)
}

fn refusal(project: &tempfile::TempDir, manifest: &ProjectManifest) -> (String, String, String, String) {
    let error = declared_native_plugins(project.path(), manifest, |_| true).unwrap_err();
    let message = error.to_string();
    let NativePluginError::InternalEngineDependency {
        plugin,
        manifest,
        dependency,
        use_instead,
    } = error
    else {
        panic!("expected an internal engine dependency refusal: {message}")
    };
    let root = std::fs::canonicalize(project.path()).unwrap();
    let manifest = manifest.strip_prefix(&root).unwrap().to_string_lossy().into_owned();
    assert!(message.contains(&dependency), "{message}");
    assert!(message.contains(&use_instead), "{message}");
    (plugin, manifest, dependency, use_instead)
}

fn accepted(project: &tempfile::TempDir, manifest: &ProjectManifest) {
    let declared = declared_native_plugins(project.path(), manifest, |_| true).unwrap();
    assert_eq!(declared.len(), 1);
}

#[test]
fn a_game_that_names_only_acacia_is_accepted() {
    let (project, manifest) = project(
        "runtime",
        ", importers = false",
        "",
        &[(
            "game",
            "[dependencies]\nacacia = { path = \"../engine/crates/acacia\", features = [\"acacia-audio\"] }\n\
             serde = \"1\"\n[dev-dependencies]\nacacia-audio-core = { path = \"../engine/crates/acacia-audio-core\" }\n\
             acacia-script-rs = { path = \"../engine/crates/acacia-script-rs\" }\n",
        )],
    );
    accepted(&project, &manifest);
}

#[test]
fn an_internal_engine_crate_is_refused_with_its_facade_module() {
    let (project, manifest) = project(
        "runtime",
        ", importers = false",
        "",
        &[(
            "game",
            "[dependencies]\nacacia = { path = \"x\" }\nacacia-audio-core = { path = \"x\" }\n",
        )],
    );
    let (plugin, manifest_path, dependency, use_instead) = refusal(&project, &manifest);
    assert_eq!(plugin, "game");
    assert_eq!(manifest_path, "game/Cargo.toml");
    assert_eq!(dependency, "acacia-audio-core");
    assert_eq!(use_instead, "`acacia::audio` with feature `acacia-audio`");
}

#[test]
fn the_script_crate_is_refused_in_favour_of_acacia_script() {
    let (project, manifest) = project(
        "runtime",
        ", importers = false",
        "",
        &[("game", "[dependencies]\nacacia-script-rs = { path = \"x\" }\n")],
    );
    let (_, _, dependency, use_instead) = refusal(&project, &manifest);
    assert_eq!(dependency, "acacia-script-rs");
    assert_eq!(
        use_instead,
        "`acacia::script` with feature `script` or `acacia::persistence` with feature `script`"
    );
}

#[test]
fn the_first_refusal_follows_table_and_name_order() {
    let (project, manifest) = project(
        "runtime",
        ", importers = false",
        "",
        &[(
            "game",
            "[dependencies]\nacacia-input = { path = \"x\" }\nacacia-ecs = { path = \"x\" }\n\
             [build-dependencies]\nacacia-core = { path = \"x\" }\n",
        )],
    );
    let (_, _, dependency, use_instead) = refusal(&project, &manifest);
    assert_eq!(dependency, "acacia-ecs");
    assert_eq!(
        use_instead,
        "`acacia::ecs` or `acacia::physics` with one of the features `acacia-physics2d`, `acacia-physics3d`"
    );
}

#[test]
fn build_and_per_target_dependencies_are_checked() {
    let (build, build_manifest) = project(
        "runtime",
        ", importers = false",
        "",
        &[("game", "[build-dependencies]\nacacia-text = { path = \"x\" }\n")],
    );
    let (_, _, dependency, use_instead) = refusal(&build, &build_manifest);
    assert_eq!(dependency, "acacia-text");
    assert_eq!(use_instead, "`acacia::rendering` with feature `acacia-rendering`");

    let (target, target_manifest) = project(
        "runtime",
        ", importers = false",
        "",
        &[(
            "game",
            "[target.'cfg(target_os = \"linux\")'.dependencies]\nacacia-physics2d-rapier = { path = \"x\" }\n",
        )],
    );
    let (_, _, dependency, use_instead) = refusal(&target, &target_manifest);
    assert_eq!(dependency, "acacia-physics2d-rapier");
    assert_eq!(
        use_instead,
        "`acacia::physics` with feature `acacia-physics2d` or `acacia::physics2d` with feature `acacia-physics2d`"
    );
}

#[test]
fn a_renamed_or_inherited_dependency_is_checked_by_its_package() {
    let (renamed, renamed_manifest) = project(
        "runtime",
        ", importers = false",
        "",
        &[(
            "game",
            "[dependencies]\nnet = { package = \"acacia-net\", path = \"x\" }\n",
        )],
    );
    let (_, _, dependency, use_instead) = refusal(&renamed, &renamed_manifest);
    assert_eq!(dependency, "acacia-net");
    assert_eq!(use_instead, "`acacia::networking` with feature `acacia-networking`");

    let (inherited, inherited_manifest) = project(
        "runtime",
        ", importers = false",
        "[workspace.dependencies]\nstore = { package = \"acacia-storage\", path = \"x\" }\n",
        &[("game", "[dependencies]\nstore = { workspace = true }\n")],
    );
    let (_, _, dependency, use_instead) = refusal(&inherited, &inherited_manifest);
    assert_eq!(dependency, "acacia-storage");
    assert_eq!(use_instead, "`acacia::persistence` with feature `acacia-persistence`");

    let (facade_renamed, facade_renamed_manifest) = project(
        "runtime",
        ", importers = false",
        "",
        &[("game", "[dependencies]\nacacia-cloth = { path = \"x\" }\n")],
    );
    let (_, _, dependency, use_instead) = refusal(&facade_renamed, &facade_renamed_manifest);
    assert_eq!(dependency, "acacia-cloth");
    assert_eq!(use_instead, "`acacia::cloth` with feature `acacia-cloth`");
}

#[test]
fn a_crate_reached_through_a_game_crate_is_refused_at_that_crate() {
    let (project, manifest) = project(
        "runtime",
        ", importers = false",
        "[workspace.dependencies]\nshared = { path = \"crates/shared\" }\n",
        &[
            (
                "game",
                "[dependencies]\nacacia = { path = \"x\" }\nshared = { workspace = true }\n\
                 local = { path = \"../crates/local\" }\n",
            ),
            ("crates/local", "[dependencies]\nacacia = { path = \"x\" }\n"),
            (
                "crates/shared",
                "[dependencies]\nlocal = { path = \"../local\" }\n[dev-dependencies]\nacacia-ecs = { path = \"x\" }\n\
                 [target.'cfg(unix)'.build-dependencies]\nacacia-boot = { path = \"x\" }\n",
            ),
        ],
    );
    let (_, manifest_path, dependency, use_instead) = refusal(&project, &manifest);
    assert_eq!(manifest_path, "crates/shared/Cargo.toml");
    assert_eq!(dependency, "acacia-boot");
    assert!(use_instead.starts_with("`acacia"), "{use_instead}");
}

#[test]
fn a_dependency_only_the_test_feature_turns_on_is_test_code() {
    let (only, only_manifest) = project(
        "runtime",
        ", importers = false",
        "",
        &[(
            "game",
            "[features]\nacacia-tests = [\"dep:acacia-test\", \"acacia-test/fixtures\"]\nserver = []\n\
             [dependencies]\nacacia = { path = \"x\" }\nacacia-test = { path = \"x\", optional = true }\n",
        )],
    );
    accepted(&only, &only_manifest);

    for other in ["dep:acacia-test", "acacia-test", "acacia-test/fixtures", "acacia-tests"] {
        let (shared, shared_manifest) = project(
            "runtime",
            ", importers = false",
            "",
            &[(
                "game",
                &format!(
                    "[features]\nacacia-tests = [\"dep:acacia-test\"]\nserver = [\"{other}\"]\n\
                     [dependencies]\nacacia-test = {{ path = \"x\", optional = true }}\n"
                ),
            )],
        );
        let (_, _, dependency, _) = refusal(&shared, &shared_manifest);
        assert_eq!(dependency, "acacia-test", "{other}");
    }

    let (weak, weak_manifest) = project(
        "runtime",
        ", importers = false",
        "",
        &[(
            "game",
            "[features]\nacacia-tests = [\"dep:acacia-test\"]\nserver = [\"acacia-test?/fixtures\"]\n\
             [dependencies]\nacacia-test = { path = \"x\", optional = true }\n",
        )],
    );
    accepted(&weak, &weak_manifest);

    for project_feature in ["acacia-tests", "acacia-test", "acacia-test/fixtures"] {
        let (selected, selected_manifest) = project(
            "runtime",
            &format!(", importers = false, features = [\"{project_feature}\"]"),
            "",
            &[(
                "game",
                "[features]\nacacia-tests = [\"dep:acacia-test\"]\n\
                 [dependencies]\nacacia-test = { path = \"x\", optional = true }\n",
            )],
        );
        let (_, _, dependency, _) = refusal(&selected, &selected_manifest);
        assert_eq!(dependency, "acacia-test", "{project_feature}");
    }

    let (unnamed, unnamed_manifest) = project(
        "runtime",
        ", importers = false",
        "",
        &[(
            "game",
            "[features]\nacacia-tests = []\n[dependencies]\nacacia-test = { path = \"x\", optional = true }\n",
        )],
    );
    let (_, _, dependency, _) = refusal(&unnamed, &unnamed_manifest);
    assert_eq!(dependency, "acacia-test");
}

#[test]
fn importer_and_editor_plugins_name_only_acacia_too() {
    for (kind, dependency, use_instead) in [
        (
            ", importers = true",
            "acacia-asset",
            "`acacia::editor::assets` with feature `editor-assets`",
        ),
        (", importers = true", "acacia-dylib", "`acacia::plugin`"),
        (
            ", importers = false, editor = true",
            "acacia-editor-rs",
            "`acacia::editor` with feature `editor`",
        ),
        (", importers = false, editor = true", "acacia-dylib", "`acacia::plugin`"),
        (", importers = false", "acacia-dylib", "`acacia::plugin`"),
    ] {
        let body = format!("[dependencies]\n{dependency} = {{ path = \"x\" }}\n");
        let (project, manifest) = project("runtime", kind, "", &[("game", &body)]);
        let (_, _, refused, instead) = refusal(&project, &manifest);
        assert_eq!(
            (refused.as_str(), instead.as_str()),
            (dependency, use_instead),
            "{kind}"
        );
    }

    let (project, manifest) = project(
        "runtime",
        ", importers = true, editor = true",
        "",
        &[(
            "game",
            "[dependencies]\nacacia = { path = \"x\", features = [\"importer\", \"editor\"] }\n",
        )],
    );
    accepted(&project, &manifest);
}

#[test]
fn a_tool_project_names_any_engine_crate() {
    let (project, manifest) = project(
        "tool",
        ", importers = false",
        "",
        &[("game", "[dependencies]\nacacia-editor = { path = \"x\" }\n")],
    );
    accepted(&project, &manifest);
}

#[test]
fn a_package_without_a_module_names_its_feature() {
    let (project, manifest) = project(
        "runtime",
        ", importers = false",
        "",
        &[("game", "[dependencies]\nacacia-compute-ffi = { path = \"x\" }\n")],
    );
    let (_, _, dependency, use_instead) = refusal(&project, &manifest);
    assert_eq!(dependency, "acacia-compute-ffi");
    assert_eq!(use_instead, "`acacia` with feature `acacia-compute`");
}

#[test]
fn a_crate_the_facade_exposes_whole_names_its_module() {
    let (project, manifest) = project(
        "runtime",
        ", importers = false",
        "",
        &[("game", "[dependencies]\nacacia-ui = { path = \"x\" }\n")],
    );
    let (_, _, dependency, use_instead) = refusal(&project, &manifest);
    assert_eq!(dependency, "acacia-ui");
    assert_eq!(use_instead, "`acacia::ui` with feature `acacia-ui`");
}

#[test]
fn a_module_behind_more_than_one_facade_feature_names_them_all() {
    let (project, manifest) = project(
        "runtime",
        ", importers = false",
        "",
        &[("game", "[dependencies]\nacacia-vfx = { path = \"x\" }\n")],
    );
    let (_, _, _, use_instead) = refusal(&project, &manifest);
    assert_eq!(
        use_instead,
        "`acacia::particles` with one of the features `acacia-particles2d`, `acacia-particles3d`"
    );
}

#[test]
fn a_crate_with_a_module_per_dimension_names_each() {
    let (project, manifest) = project(
        "runtime",
        ", importers = false",
        "",
        &[("game", "[dependencies]\nacacia-tilemap = { path = \"x\" }\n")],
    );
    let (_, _, _, use_instead) = refusal(&project, &manifest);
    assert_eq!(
        use_instead,
        "`acacia::tilemap2d` with feature `acacia-tilemap` or `acacia::tilemap3d` with feature `acacia-tilemap3d`"
    );
}

#[test]
fn an_unreadable_game_crate_is_a_manifest_error() {
    let (project, manifest) = project(
        "runtime",
        ", importers = false",
        "",
        &[("game", "[dependencies]\nlocal = { path = \"../local\" }\n")],
    );
    std::fs::create_dir_all(project.path().join("local")).unwrap();
    std::fs::write(project.path().join("local/Cargo.toml"), "[package\n").unwrap();
    let error = declared_native_plugins(project.path(), &manifest, |_| true).unwrap_err();
    assert!(matches!(error, NativePluginError::ParseManifest { .. }), "{error}");
}

#[test]
fn every_facade_module_is_read_from_the_facade_source() {
    let root = acacia_paths::engine_source_root();
    let source = std::fs::read_to_string(root.join("crates/acacia/src/lib.rs")).unwrap();
    let declared = source
        .lines()
        .filter(|line| {
            let text = line.trim_start();
            text.starts_with("pub use ") && (text.contains("::script") || *line == text && !text.contains("::"))
        })
        .count();
    let modules = super::facade_modules(&root);
    assert_eq!(modules.len(), declared);
    for module in &modules {
        assert!(
            root.join("crates")
                .join(&module.crate_name)
                .join("Cargo.toml")
                .is_file(),
            "{} is not an engine crate",
            module.crate_name
        );
    }
    assert!(
        modules
            .iter()
            .any(|module| module.name == "script" && module.features == ["script"])
    );
    assert!(
        modules
            .iter()
            .any(|module| module.crate_name == "acacia-ui" && module.name == "ui")
    );
    assert!(modules.iter().all(|module| module.name != "net"));
    assert!(modules.iter().any(|module| module.crate_name == "acacia-asset"
        && module.name == "editor::assets"
        && module.features == ["editor-assets"]));
    assert!(modules.iter().any(|module| module.crate_name == "acacia-editor-rs"
        && module.name == "editor::authoring"
        && module.features == ["editor"]));
}

fn editor_project(kind: &str, plugin: &str, crates: &[(&str, &str)]) -> (tempfile::TempDir, ProjectManifest) {
    let project = tempfile::tempdir().unwrap();
    let members = crates
        .iter()
        .map(|(directory, _)| format!("\"{directory}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project.path().join("Cargo.toml"),
        format!("[workspace]\nresolver = \"3\"\nmembers = [{members}]\n"),
    )
    .unwrap();
    for (directory, body) in crates {
        let crate_dir = project.path().join(directory);
        std::fs::create_dir_all(&crate_dir).unwrap();
        let name = Path::new(directory).file_name().unwrap().to_str().unwrap();
        std::fs::write(
            crate_dir.join("Cargo.toml"),
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{body}"),
        )
        .unwrap();
    }
    let manifest = ProjectManifest::from_toml(&format!(
        "[project]\nname = \"guarded-editor\"\nkind = \"{kind}\"\n\n[engine]\nversion = \"0.1.0\"\n\n\
         [engine.packages]\nenabled = []\n\n[editor_plugins]\npanel = {{ path = \"panel\"{plugin} }}\n"
    ))
    .unwrap();
    (project, manifest)
}

#[test]
fn editor_plugins_in_runtime_projects_must_depend_only_on_acacia() {
    let engine = acacia_paths::engine_source_root();

    let (accepted_project, accepted_manifest) = editor_project(
        "runtime",
        "",
        &[(
            "panel",
            "[features]\nacacia-tests = [\"dep:acacia-test\"]\n\
             [dependencies]\nacacia = { path = \"x\", features = [\"editor\"] }\n\
             acacia-test = { path = \"x\", optional = true }\n\
             [dev-dependencies]\nacacia-editor-rs = { path = \"x\" }\n",
        )],
    );
    crate::native_plugins::editor_image::check_editor_plugin_dependencies(
        accepted_project.path(),
        &engine,
        &accepted_manifest,
    )
    .unwrap();

    let (refused_project, refused_manifest) = editor_project(
        "runtime",
        "",
        &[("panel", "[dependencies]\nacacia-editor-rs = { path = \"x\" }\n")],
    );
    let error =
        crate::native_plugins::editor_image::build(refused_project.path(), &refused_manifest, &|| false).unwrap_err();
    let crate::native_plugins::editor_image::EditorImageError::NativePlugin(
        NativePluginError::InternalEngineDependency {
            plugin,
            dependency,
            use_instead,
            ..
        },
    ) = error
    else {
        panic!("expected an internal engine dependency refusal: {error}");
    };
    assert_eq!(plugin, "panel");
    assert_eq!(dependency, "acacia-editor-rs");
    assert_eq!(use_instead, "`acacia::editor` with feature `editor`");

    let (transitive_project, transitive_manifest) = editor_project(
        "runtime",
        "",
        &[
            ("panel", "[dependencies]\nhelper = { path = \"../helper\" }\n"),
            ("helper", "[dependencies]\nacacia-dylib = { path = \"x\" }\n"),
        ],
    );
    let error = crate::native_plugins::editor_image::check_editor_plugin_dependencies(
        transitive_project.path(),
        &engine,
        &transitive_manifest,
    )
    .unwrap_err();
    assert!(
        matches!(
            error,
            crate::native_plugins::editor_image::EditorImageError::NativePlugin(
                NativePluginError::InternalEngineDependency { ref dependency, .. }
            ) if dependency == "acacia-dylib"
        ),
        "{error}"
    );
}

#[test]
fn editor_plugins_in_tool_projects_are_exempt_from_engine_dependency_check() {
    let engine = acacia_paths::engine_source_root();
    let (tool_project, tool_manifest) = editor_project(
        "tool",
        "",
        &[(
            "panel",
            "[dependencies]\nacacia-editor-rs = { path = \"x\" }\nacacia-script-rs = { path = \"x\" }\n",
        )],
    );
    crate::native_plugins::editor_image::check_editor_plugin_dependencies(tool_project.path(), &engine, &tool_manifest)
        .unwrap();
}

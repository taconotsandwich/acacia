use std::{fs, path::Path};

use tempfile::TempDir;

use super::*;

fn write(path: &Path, contents: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, contents).unwrap();
}

#[test]
fn missing_acaciaignore_loads_as_empty_rule_set() {
    let project = TempDir::new().unwrap();
    let ignore = ProjectIgnore::load(project.path()).unwrap();
    assert!(ignore.is_empty());
    assert!(!ignore.is_ignored_relative("assets/hero.png", false));
    assert!(ignore.is_ignore_file(&project.path().join(".acaciaignore")));
    assert!(!ignore.is_ignore_file(&project.path().join("demo.acaprj")));
}

#[test]
fn loads_root_and_nested_acaciaignore_and_skips_generated_dirs() {
    let project = TempDir::new().unwrap();
    let root = project.path();
    write(&root.join(".acaciaignore"), b"*.psd\nassets/wip/\n");
    write(&root.join("assets/.acaciaignore"), b"!keep.psd\n");
    write(&root.join("builds/.acaciaignore"), b"*.png\n");
    write(&root.join("caches/.acaciaignore"), b"*.png\n");
    write(&root.join("target/.acaciaignore"), b"*.png\n");

    let ignore = ProjectIgnore::load(root).unwrap();
    assert!(!ignore.is_empty());
    assert!(ignore.is_ignored_relative("assets/art/hero.psd", false));
    assert!(!ignore.is_ignored_relative("assets/keep.psd", false));
    assert!(ignore.is_ignored_relative("assets/wip/draft.png", false));
    assert!(ignore.is_ignored(&root.join("assets/wip"), true));
    assert!(!ignore.is_ignored_relative("builds/out.png", false));
    assert!(!ignore.is_ignored_relative("caches/out.png", false));
    assert!(!ignore.is_ignored_relative("target/out.png", false));
    assert_eq!(ignore.rules().filename(), ACACIA_IGNORE_FILE);
}

#[test]
fn empty_constructor_ignores_nothing() {
    let project = TempDir::new().unwrap();
    let ignore = ProjectIgnore::empty(project.path());
    assert!(ignore.is_empty());
    assert!(!ignore.is_ignored_relative("assets/anything.psd", false));
}

#[test]
fn invalid_acaciaignore_pattern_returns_error() {
    let project = TempDir::new().unwrap();
    write(&project.path().join(".acaciaignore"), b"[z-a]\n");

    let error = ProjectIgnore::load(project.path()).unwrap_err();
    assert!(matches!(error, IgnoreError::ParseRule { .. }));
}

#[test]
fn rules_stop_at_project_root_and_ignore_gitignore() {
    let outer = TempDir::new().unwrap();
    let project = outer.path().join("game");
    write(&outer.path().join(".acaciaignore"), b"*.png\n");
    write(&project.join(".gitignore"), b"*.png\n");
    write(&project.join("assets/hero.png"), b"png");

    let ignore = ProjectIgnore::load(&project).unwrap();
    assert!(ignore.is_empty());
    assert!(!ignore.is_ignored_relative("assets/hero.png", false));
}

#[test]
fn manifest_and_acaciaignore_cannot_be_ignored() {
    let project = TempDir::new().unwrap();
    let root = project.path();
    write(&root.join(".acaciaignore"), b"*\n");
    write(&root.join("my-game.acaprj"), b"");
    write(&root.join("assets/.acaciaignore"), b"");
    write(&root.join("assets/nested.acaprj"), b"");

    let ignore = ProjectIgnore::load(root).unwrap();
    assert!(ignore.is_ignored_relative("assets/hero.png", false));
    assert!(ignore.is_ignored_relative("assets/nested.acaprj", false));
    assert!(!ignore.is_ignored_relative("my-game.acaprj", false));
    assert!(!ignore.is_ignored(&root.join("my-game.acaprj"), false));
    assert!(!ignore.is_ignored_relative(".acaciaignore", false));
    assert!(!ignore.is_ignored(&root.join(".acaciaignore"), false));
    assert!(!ignore.is_ignored_relative("assets/.acaciaignore", false));
    assert!(!ignore.is_ignored(&root.join("assets/.acaciaignore"), false));
}

#[test]
fn load_skips_native_plugin_script_crate_directories() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    let script_crate = root.join("assets/scripts/rust");
    std::fs::create_dir_all(&script_crate).unwrap();
    std::fs::write(
        root.join("game.acaprj"),
        concat!(
            "[engine.packages]\nenabled = []\n\n",
            "[native_plugins]\n",
            "game = { path = \"assets/scripts/rust\", importers = false }\n",
        ),
    )
    .unwrap();
    // Invalid rule inside a script crate must never be read.
    std::fs::write(script_crate.join(".acaciaignore"), "[z-a]\n").unwrap();

    let ignore = ProjectIgnore::load(root).expect("script crate directory must not be scanned");
    assert!(ignore.is_empty());
}

#[test]
fn load_skips_imports_store_and_unreadable_subdirectories() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    write(&root.join("imports/.acaciaignore"), b"[z-a]\n");

    #[cfg(unix)]
    let locked = {
        use std::os::unix::fs::PermissionsExt;
        let locked = root.join("unreadable-folder");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        locked
    };

    let loaded = ProjectIgnore::load(root);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755));
    }

    let ignore = loaded.expect("imports store and unreadable subdirs must not fail load");
    assert!(ignore.is_empty());
}

#[test]
fn filter_registry_and_validate_node_references_cover_primary_and_subassets() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    write(&root.join(".acaciaignore"), b"assets/raw/\n");
    let ignore = ProjectIgnore::load(root).unwrap();

    let keep = acacia_core::AssetId::from_uuid(uuid::Uuid::from_u128(1));
    let ignored = acacia_core::AssetId::from_uuid(uuid::Uuid::from_u128(2));
    let mut registry = acacia_asset::AssetRegistry::from_toml(&format!(
        r#"schema = 0

[[assets]]
id = "{keep}"
path = "assets/keep.png"
type_name = "acacia.asset.texture"
key = "project://assets/keep.png"

[[assets]]
id = "{ignored}"
path = "assets/raw/sheet.png"
type_name = "acacia.asset.texture"
key = "project://assets/raw/sheet.png"

[assets.importer]
importer_id = "test.texture"
settings = {{}}
"#
    ))
    .unwrap();
    let ignored_sub = registry
        .register_generated_subasset(ignored, "sprite", "acacia.asset.sprite")
        .unwrap();

    let filtered = ignore.filter_registry(&registry);
    assert!(filtered.lookup(keep).is_some());
    assert!(filtered.lookup(ignored).is_none());
    assert!(filtered.lookup(ignored_sub).is_none());
    assert!(registry.lookup(ignored).is_some(), "source registry is not mutated");

    let issues = ignore.validate_node_references(
        [("Prop", "assets/raw/prop.acacia"), ("Ok", "assets/keep.acacia")],
        [
            (keep, "Hero.Sprite".to_string()),
            (ignored_sub, "Hero.Sprite".to_string()),
        ],
        Some(&registry),
    );
    assert_eq!(issues.len(), 2, "{issues:?}");
    assert!(issues[0].contains("assets/raw/prop.acacia") && issues[0].contains(".acaciaignore"));
    assert!(issues[1].contains(&ignored_sub.to_string()) && issues[1].contains(".acaciaignore"));
}

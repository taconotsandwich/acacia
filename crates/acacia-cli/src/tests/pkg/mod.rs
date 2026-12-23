use super::*;

fn create_test_project(dir: &Path, packages_toml: &str) -> PathBuf {
    let project_dir = dir.join("test-project");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::write(
        project_dir.join("acacia.toml"),
        format!(
            r#"[project]
name = "test-game"

[engine]
version = "0.1.0"

{packages_toml}
"#
        ),
    )
    .unwrap();
    project_dir
}

#[test]
fn cmd_pkg_new_creates_scaffold() {
    let dir = tempfile::tempdir().unwrap();
    let pkg_path = dir.path().join("my-package");

    cmd_pkg_new(pkg_path.to_str().unwrap()).unwrap();

    assert!(pkg_path.join("package.toml").exists());
    assert!(pkg_path.join("assets").is_dir());
    assert!(pkg_path.join("node_assets").is_dir());
    assert!(pkg_path.join("dotnet/MyPackage/MyPackage.csproj").exists());
    let global_json_path = pkg_path.join("global.json");
    let generated_pin = std::fs::read(&global_json_path).unwrap();
    acacia_project::scaffold::write_dotnet_global_json(&pkg_path).unwrap();
    assert_eq!(
        std::fs::read(global_json_path).unwrap(),
        generated_pin,
        "the generated managed SDK pin must be semantically accepted without replacement"
    );
    assert!(pkg_path.join(".gitignore").exists());

    let manifest_str = std::fs::read_to_string(pkg_path.join("package.toml")).unwrap();
    let manifest = PackageManifest::from_toml(&manifest_str).unwrap();
    assert_eq!(manifest.package.name, "my-package");
}

#[test]
fn cmd_pkg_new_rejects_invalid_package_name() {
    let dir = tempfile::tempdir().unwrap();
    let pkg_path = dir.path().join("bad package");

    let result = cmd_pkg_new(pkg_path.to_str().unwrap());
    assert!(matches!(
        result,
        Err(CliError::InvalidPackageName {
            kind: "package name",
            ..
        })
    ));
}

#[test]
fn cmd_pkg_list_no_lockfile() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = create_test_project(dir.path(), "");
    cmd_pkg_list(&project_dir).unwrap();
}

#[test]
fn cmd_pkg_list_with_lockfile() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = create_test_project(dir.path(), "");
    std::fs::write(
        project_dir.join("packages.lock"),
        format!(
            r#"version = {LOCKFILE_VERSION}

[[package]]
name = "test-pkg"
version = "1.0.0"
source = "git+https://example.com/test-pkg?tag=v1.0.0"
commit = "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b0"
dependencies = []
"#,
            LOCKFILE_VERSION = acacia_pkg::lockfile::LOCKFILE_VERSION
        ),
    )
    .unwrap();

    cmd_pkg_list(&project_dir).unwrap();
}

#[test]
fn cmd_pkg_remove_of_required_dep_fails() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = create_test_project(dir.path(), "");
    std::fs::write(
        project_dir.join("packages.lock"),
        format!(
            r#"version = {LOCKFILE_VERSION}

[[package]]
name = "base"
version = "1.0.0"
source = "src"
commit = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
dependencies = ["utils"]

[[package]]
name = "utils"
version = "1.0.0"
source = "src"
commit = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
dependencies = []
"#,
            LOCKFILE_VERSION = acacia_pkg::lockfile::LOCKFILE_VERSION
        ),
    )
    .unwrap();

    let result = cmd_pkg_remove(&project_dir, "utils");
    assert!(matches!(
        result,
        Err(CliError::Pkg(PkgError::DependencyRequired { ref name, ref dependent }))
            if name == "utils" && dependent == "base"
    ));
}

#[test]
fn cmd_pkg_remove_leaf_succeeds() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = create_test_project(
        dir.path(),
        r#"[packages]
leaf = { path = "../leaf" }
"#,
    );
    std::fs::write(
        project_dir.join("packages.lock"),
        format!(
            r#"version = {LOCKFILE_VERSION}

[[package]]
name = "leaf"
version = "1.0.0"
source = "src"
commit = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
dependencies = []
"#,
            LOCKFILE_VERSION = acacia_pkg::lockfile::LOCKFILE_VERSION
        ),
    )
    .unwrap();

    cmd_pkg_remove(&project_dir, "leaf").unwrap();

    let content = std::fs::read_to_string(project_dir.join("acacia.toml")).unwrap();
    assert!(!content.contains("leaf"), "leaf should be removed from acacia.toml");

    let lockfile_content = std::fs::read_to_string(project_dir.join("packages.lock")).unwrap();
    assert!(
        !lockfile_content.contains("leaf"),
        "leaf should be removed from lockfile"
    );
}

#[test]
fn cmd_pkg_remove_refuses_a_bad_name_and_leaves_both_files_as_they_were() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = create_test_project(
        dir.path(),
        r#"[packages]
".." = { path = "../dotdot" }
leaf = { path = "../leaf" }
"#,
    );
    let lockfile = format!(
        r#"# Not in the form Lockfile::to_toml writes, so any rewrite shows.
version = {LOCKFILE_VERSION}

[[package]]
name = "leaf"
version = "1.0.0"
source = "src"
commit = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
dependencies = []
"#,
        LOCKFILE_VERSION = acacia_pkg::lockfile::LOCKFILE_VERSION
    );
    std::fs::write(project_dir.join("packages.lock"), &lockfile).unwrap();
    let manifest = std::fs::read(project_dir.join("acacia.toml")).unwrap();
    let victim = project_dir.join("caches/victim");
    std::fs::create_dir_all(&victim).unwrap();
    std::fs::write(victim.join("kept.txt"), "kept").unwrap();

    for name in ["..", "../victim", victim.to_str().unwrap(), ".hidden", "nul"] {
        let result = cmd_pkg_remove(&project_dir, name);
        assert!(
            matches!(
                &result,
                Err(CliError::InvalidPackageName { kind: "package name", name: refused, .. }) if refused == name
            ),
            "{name}: {result:?}"
        );
        assert_eq!(
            std::fs::read(project_dir.join("acacia.toml")).unwrap(),
            manifest,
            "{name}"
        );
        assert_eq!(
            std::fs::read_to_string(project_dir.join("packages.lock")).unwrap(),
            lockfile,
            "{name}"
        );
        assert_eq!(
            std::fs::read_to_string(victim.join("kept.txt")).unwrap(),
            "kept",
            "{name}"
        );
    }
}

#[test]
fn scaffold_gitignore_includes_packages() {
    let dir = tempfile::tempdir().unwrap();
    let project_path = dir.path().join("gitignore-test");
    acacia_project::scaffold::create_project(
        &project_path,
        "test",
        acacia_project::scaffold::ScaffoldOptions::default(),
    )
    .unwrap();

    let content = std::fs::read_to_string(project_path.join(".gitignore")).unwrap();
    assert!(
        content.contains("caches/"),
        "gitignore should include caches/, which covers the package checkouts"
    );
    assert!(!content.contains("acacia.local.toml"));
}

#[test]
fn cmd_pkg_add_with_non_package_path_fails() {
    let dir = tempfile::tempdir().unwrap();
    let project_dir = create_test_project(dir.path(), "");
    let empty_dir = dir.path().join("not-a-package");
    std::fs::create_dir_all(&empty_dir).unwrap();

    let result = cmd_pkg_add(&project_dir, empty_dir.to_str().unwrap(), None, None, true);
    assert!(matches!(result, Err(CliError::Pkg(PkgError::NotAPackage(_)))));
}

#[test]
fn convert_raw_deps_rejects_multiple_sources() {
    let mut raw = HashMap::new();
    raw.insert(
        "pixel-fx".to_string(),
        acacia_project::manifest::RawPackageDep {
            git: Some("https://example.com/pixel-fx".to_string()),
            tag: Some("v1.0.0".to_string()),
            branch: None,
            rev: None,
            path: Some("../pixel-fx".to_string()),
            registry: None,
            version: None,
        },
    );

    assert!(matches!(
        convert_raw_deps(&raw),
        Err(CliError::DependencySourceCount { ref name }) if name == "pixel-fx"
    ));
}

#[test]
fn convert_raw_deps_rejects_multiple_git_selectors() {
    let mut raw = HashMap::new();
    raw.insert(
        "pixel-fx".to_string(),
        acacia_project::manifest::RawPackageDep {
            git: Some("https://example.com/pixel-fx".to_string()),
            tag: Some("v1.0.0".to_string()),
            branch: Some("main".to_string()),
            rev: None,
            path: None,
            registry: None,
            version: None,
        },
    );

    assert!(matches!(
        convert_raw_deps(&raw),
        Err(CliError::GitDependencySelectorCount { ref name }) if name == "pixel-fx"
    ));
}

#[test]
fn convert_raw_deps_rejects_invalid_registry_range() {
    let mut raw = HashMap::new();
    raw.insert(
        "pixel-fx".to_string(),
        acacia_project::manifest::RawPackageDep {
            git: None,
            tag: None,
            branch: None,
            rev: None,
            path: None,
            registry: Some(true),
            version: Some("latest".to_string()),
        },
    );

    assert!(matches!(
        convert_raw_deps(&raw),
        Err(CliError::RegistryDependencyInvalidVersion { ref name, .. }) if name == "pixel-fx"
    ));
}

#[test]
fn to_pascal_case_converts() {
    assert_eq!(to_pascal_case("pixel-fx"), "PixelFx");
    assert_eq!(to_pascal_case("ui-toolkit"), "UiToolkit");
    assert_eq!(to_pascal_case("simple"), "Simple");
    assert_eq!(to_pascal_case("my_cool_package"), "MyCoolPackage");
}

#[test]
fn parse_source_url_extracts_git_url() {
    assert_eq!(
        parse_source_url("git+https://github.com/foo/bar?tag=v1.0.0"),
        "https://github.com/foo/bar"
    );
    assert_eq!(
        parse_source_url("git+git@github.com:foo/bar.git?branch=main"),
        "git@github.com:foo/bar.git"
    );
}

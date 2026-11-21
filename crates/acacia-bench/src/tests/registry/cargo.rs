use super::*;

fn target(runner: &str, field: &str, name: &str) -> BenchmarkTarget {
    toml::from_str(&format!(
        "id='fixture-target'\nsets=['fixture']\nrunner='{runner}'\npackage='fixture-package'\n{field}='{name}'\ncases=['fixture.case']\n"
    ))
    .unwrap()
}

fn workspace(member: &str, manifest: &str) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("Cargo.toml"),
        format!("[workspace]\nmembers=['{member}']\n"),
    )
    .unwrap();
    let package = directory.path().join(member);
    fs::create_dir_all(&package).unwrap();
    fs::write(package.join("Cargo.toml"), manifest).unwrap();
    directory
}

fn one(target: BenchmarkTarget) -> BTreeMap<String, BenchmarkTarget> {
    BTreeMap::from([(target.id.clone(), target)])
}

#[test]
fn cargo_inputs_come_from_the_member_manifest_not_the_package_name() {
    let directory = workspace(
        "nested/another-directory",
        "[package]\nname='fixture-package'\n[[bench]]\nname='fixture-bench'\nrequired-features=['parallel','dimension-3d']\n",
    );
    let mut targets = one(target("cargo-instructions", "bench", "fixture-bench"));
    hydrate(directory.path(), &mut targets).unwrap();
    let target = &targets["fixture-target"];
    assert_eq!(target.features, ["parallel", "dimension-3d"]);
    assert_eq!(
        Path::new(target.project.as_deref().unwrap()),
        Path::new("nested/another-directory/Cargo.toml")
    );
}

#[test]
fn example_inputs_default_to_no_features_and_refresh_derived_values() {
    let directory = workspace(
        "nested/example",
        "[package]\nname='fixture-package'\n[[example]]\nname='fixture-example'\n",
    );
    let mut target = target("cargo-example", "example", "fixture-example");
    target.features = vec!["stale".into()];
    target.project = Some("stale/Cargo.toml".into());
    let mut targets = one(target);
    hydrate(directory.path(), &mut targets).unwrap();
    let target = &targets["fixture-target"];
    assert!(target.features.is_empty());
    assert_eq!(
        Path::new(target.project.as_deref().unwrap()),
        Path::new("nested/example/Cargo.toml")
    );
}

#[test]
fn missing_package_sections_and_targets_are_errors_with_context() {
    for (manifest, expected) in [
        ("[workspace]\nmembers=[]\n", "has no [package] name"),
        (
            "[package]\nname='fixture-package'\n",
            "Cargo bench absent is missing",
        ),
        (
            "[package]\nname='unrelated-package'\n",
            "Cargo package fixture-package is not a member",
        ),
        (
            "[package]\nname='fixture-package'\n[[bench]]\nname='absent'\nrequired-features=['good', 2]\n",
            "required-features for bench absent must contain strings",
        ),
    ] {
        let directory = workspace("nested/package", manifest);
        let mut targets = one(target("cargo-instructions", "bench", "absent"));
        let error = hydrate(directory.path(), &mut targets).unwrap_err();
        assert!(error.contains("fixture-target"), "{error}");
        assert!(error.contains("Cargo.toml"), "{error}");
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn standalone_package_manifests_are_supported() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("Cargo.toml"),
        "[package]\nname='fixture-package'\n[[example]]\nname='fixture-example'\nrequired-features=['benchmark']\n",
    )
    .unwrap();
    let mut targets = one(target("cargo-example", "example", "fixture-example"));
    hydrate(directory.path(), &mut targets).unwrap();
    assert_eq!(targets["fixture-target"].features, ["benchmark"]);
    assert_eq!(
        targets["fixture-target"].project.as_deref(),
        Some("Cargo.toml")
    );
}

#[test]
fn non_cargo_targets_do_not_require_a_cargo_manifest() {
    let directory = tempfile::tempdir().unwrap();
    let mut target = target("cargo-example", "example", "fixture-example");
    target.runner = Runner::Command;
    target.project = Some("external-program".into());
    let mut targets = one(target);
    hydrate(directory.path(), &mut targets).unwrap();
    assert_eq!(
        targets["fixture-target"].project.as_deref(),
        Some("external-program")
    );
}

fn package(root: &Path, directory: &str, contents: &str) {
    let directory = root.join(directory);
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("Cargo.toml"), contents).unwrap();
}

#[test]
fn examples_in_implicit_nested_members_use_the_declared_package_name() {
    let directory = workspace(
        "app-directory",
        "[package]\nname='application-package'\n[dependencies]\nui={package='fixture-package',path='../nested/unrelated-ui-directory'}\n",
    );
    package(
        directory.path(),
        "nested/unrelated-ui-directory",
        "[package]\nname='fixture-package'\n[[example]]\nname='fixture-example'\nrequired-features=['editor-benchmarks']\n",
    );
    let mut targets = one(target("cargo-example", "example", "fixture-example"));
    hydrate(&directory.path().join("app-directory/.."), &mut targets).unwrap();
    let target = &targets["fixture-target"];
    assert_eq!(target.features, ["editor-benchmarks"]);
    assert_eq!(
        Path::new(target.project.as_deref().unwrap()),
        Path::new("nested/unrelated-ui-directory/Cargo.toml")
    );
}

#[test]
fn local_dependencies_include_dev_build_target_and_workspace_inheritance() {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("Cargo.toml"),
        "[workspace]\nmembers=['app-directory','nested/ui-directory']\n[workspace.dependencies]\nui-alias={package='fixture-package',path='nested/./ui-directory'}\n",
    )
    .unwrap();
    package(
        directory.path(),
        "app-directory",
        "[package]\nname='application-package'\n[dependencies]\nui-alias.workspace=true\n[dev-dependencies]\ndev={path='../dev-directory'}\n[build-dependencies]\nbuild={path='../build-directory'}\n[target.'cfg(target_os = \"windows\")'.dependencies]\ntarget={path='../target-directory'}\n",
    );
    package(
        directory.path(),
        "nested/ui-directory",
        "[package]\nname='fixture-package'\n",
    );
    package(
        directory.path(),
        "dev-directory",
        "[package]\nname='dev-package'\n[dev-dependencies]\nui={path='../nested/ui-directory/../ui-directory'}\n",
    );
    package(
        directory.path(),
        "build-directory",
        "[package]\nname='build-package'\n[target.'cfg(unix)'.build-dependencies]\nui-alias.workspace=true\n",
    );
    package(
        directory.path(),
        "target-directory",
        "[package]\nname='target-package'\n[target.'cfg(windows)'.dev-dependencies]\nui-alias.workspace=true\n",
    );
    let packages = packages(&directory.path().join("app-directory/..")).unwrap();
    assert_eq!(
        packages.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "application-package",
            "build-package",
            "dev-package",
            "fixture-package",
            "target-package"
        ]
    );
}

#[test]
fn excluded_and_outside_dependencies_are_not_read_as_workspace_packages() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("project");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nmembers=['app']\nexclude=['vendor','unused-vendor']\n",
    )
    .unwrap();
    package(
        &root,
        "app",
        "[package]\nname='fixture-package'\n[dependencies]\nexcluded={path='../vendor/broken'}\nexternal={path='../../outside'}\n[[example]]\nname='fixture-example'\n",
    );
    package(&root, "vendor/broken", "this is not a Cargo manifest");
    package(directory.path(), "outside", "this is not a Cargo manifest");
    let mut targets = one(target("cargo-example", "example", "fixture-example"));
    hydrate(&root, &mut targets).unwrap();
    assert_eq!(
        Path::new(targets["fixture-target"].project.as_deref().unwrap()),
        Path::new("app/Cargo.toml")
    );
    assert_eq!(packages(&root).unwrap().len(), 1);
}

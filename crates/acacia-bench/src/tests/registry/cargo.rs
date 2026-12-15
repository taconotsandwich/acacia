use super::*;

fn target(runner: &str, field: &str, name: &str) -> BenchmarkTarget {
    toml::from_str(&format!(
        "id='fixture-target'\nsets=['fixture']\nrunner='{runner}'\npackage='fixture-package'\n{field}='{name}'\ncases=['fixture.case']\n"
    ))
    .unwrap()
}

fn write(path: &Path, contents: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn workspace(members: &[&str]) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    let members = members
        .iter()
        .map(|member| format!("'{member}'"))
        .collect::<Vec<_>>()
        .join(",");
    write(
        &directory.path().join("Cargo.toml"),
        &format!("[workspace]\nresolver='3'\nmembers=[{members}]\n"),
    );
    directory
}

fn package(root: &Path, directory: &str, name: &str, extra: &str) -> PathBuf {
    let directory = root.join(directory);
    write(
        &directory.join("Cargo.toml"),
        &format!("[package]\nname='{name}'\nversion='0.1.0'\nedition='2024'\n{extra}"),
    );
    write(&directory.join("src/lib.rs"), "");
    directory
}

fn one(target: BenchmarkTarget) -> BTreeMap<String, BenchmarkTarget> {
    BTreeMap::from([(target.id.clone(), target)])
}

fn hydrate_workspace(root: &Path, targets: &mut BTreeMap<String, BenchmarkTarget>) -> Result<(), CargoRegistryError> {
    let workspace = CargoWorkspace::load(root)?;
    hydrate(root, &workspace, targets)
}

#[test]
fn cargo_inputs_come_from_metadata_not_the_package_directory_name() {
    let directory = workspace(&["nested/another-directory"]);
    let package = package(
        directory.path(),
        "nested/another-directory",
        "fixture-package",
        "[features]\nparallel=[]\ndimension-3d=[]\n[[bench]]\nname='fixture-bench'\nrequired-features=['parallel','dimension-3d']\n",
    );
    write(&package.join("benches/fixture-bench.rs"), "fn main() {}\n");
    let mut targets = one(target("cargo-instructions", "bench", "fixture-bench"));
    hydrate_workspace(directory.path(), &mut targets).unwrap();
    let target = &targets["fixture-target"];
    assert_eq!(target.features, ["parallel", "dimension-3d"]);
    assert_eq!(target.package_features["parallel"], Vec::<String>::new());
    assert_eq!(
        Path::new(target.project.as_deref().unwrap()),
        Path::new("nested/another-directory/Cargo.toml")
    );
}

#[test]
fn auto_discovered_examples_refresh_derived_inputs() {
    let directory = workspace(&["nested/example"]);
    let package = package(directory.path(), "nested/example", "fixture-package", "");
    write(&package.join("examples/fixture-example.rs"), "fn main() {}\n");
    let mut target = target("cargo-example", "example", "fixture-example");
    target.features = vec!["stale".into()];
    target.package_features = BTreeMap::from([("stale".into(), Vec::new())]);
    target.project = Some("stale/Cargo.toml".into());
    let mut targets = one(target);
    hydrate_workspace(directory.path(), &mut targets).unwrap();
    let target = &targets["fixture-target"];
    assert!(target.features.is_empty());
    assert!(target.package_features.is_empty());
    assert_eq!(
        Path::new(target.project.as_deref().unwrap()),
        Path::new("nested/example/Cargo.toml")
    );
}

#[test]
fn glob_members_and_auto_discovered_benches_use_cargos_target_model() {
    let directory = workspace(&["nested/*"]);
    let package = package(directory.path(), "nested/unrelated-name", "fixture-package", "");
    write(&package.join("benches/fixture-bench/main.rs"), "fn main() {}\n");
    let workspace = CargoWorkspace::load(directory.path()).unwrap();
    let (metadata_package, bench) = workspace
        .resolve("fixture-package", "fixture-bench", TargetKind::Bench)
        .unwrap();
    assert_eq!(metadata_package.name.as_str(), "fixture-package");
    assert_eq!(
        bench.src_path.as_std_path(),
        package.join("benches/fixture-bench/main.rs")
    );
    let mut targets = one(target("cargo-instructions", "bench", "fixture-bench"));
    hydrate(directory.path(), &workspace, &mut targets).unwrap();
    assert_eq!(
        Path::new(targets["fixture-target"].project.as_deref().unwrap()),
        Path::new("nested/unrelated-name/Cargo.toml")
    );
}

#[test]
fn missing_packages_benches_and_examples_have_target_and_manifest_context() {
    let directory = workspace(&["nested/package"]);
    package(directory.path(), "nested/package", "fixture-package", "");
    let workspace = CargoWorkspace::load(directory.path()).unwrap();
    for (runner, field, package) in [
        ("cargo-instructions", "bench", "fixture-package"),
        ("cargo-example", "example", "fixture-package"),
        ("cargo-instructions", "bench", "unrelated-package"),
    ] {
        let mut target = target(runner, field, "absent");
        target.package = Some(package.into());
        let error = hydrate(directory.path(), &workspace, &mut one(target)).unwrap_err();
        let CargoRegistryError::ResolveTarget { target_id, source } = &error else {
            panic!("expected ResolveTarget, got {error:?}");
        };
        assert_eq!(target_id, "fixture-target");
        match (field, package) {
            ("bench", "fixture-package") => assert!(
                matches!(
                    source.as_ref(),
                    CargoRegistryError::MissingTarget {
                        label: "bench",
                        name,
                        manifest,
                    } if name == "absent" && manifest.ends_with("Cargo.toml")
                ),
                "{error}"
            ),
            ("example", "fixture-package") => assert!(
                matches!(
                    source.as_ref(),
                    CargoRegistryError::MissingTarget {
                        label: "example",
                        name,
                        manifest,
                    } if name == "absent" && manifest.ends_with("Cargo.toml")
                ),
                "{error}"
            ),
            ("bench", "unrelated-package") => assert!(
                matches!(
                    source.as_ref(),
                    CargoRegistryError::UnknownPackage { package, manifest }
                        if package == "unrelated-package" && manifest.ends_with("Cargo.toml")
                ),
                "{error}"
            ),
            _ => unreachable!(),
        }
    }
}

#[test]
fn standalone_packages_derive_required_features() {
    let directory = tempfile::tempdir().unwrap();
    let package = package(
        directory.path(),
        "",
        "fixture-package",
        "[features]\nbenchmark=[]\n[[example]]\nname='fixture-example'\nrequired-features=['benchmark']\n",
    );
    write(&package.join("examples/fixture-example.rs"), "fn main() {}\n");
    let mut targets = one(target("cargo-example", "example", "fixture-example"));
    hydrate_workspace(directory.path(), &mut targets).unwrap();
    assert_eq!(targets["fixture-target"].features, ["benchmark"]);
    assert_eq!(targets["fixture-target"].project.as_deref(), Some("Cargo.toml"));
}

#[test]
fn non_cargo_targets_need_no_cargo_manifest() {
    let directory = tempfile::tempdir().unwrap();
    let mut target = target("cargo-example", "example", "fixture-example");
    target.runner = Runner::Command;
    target.project = Some("external-program".into());
    let mut targets = one(target);
    hydrate(directory.path(), &CargoWorkspace::default(), &mut targets).unwrap();
    assert_eq!(targets["fixture-target"].project.as_deref(), Some("external-program"));
}

#[test]
fn implicit_local_members_are_resolved_by_their_declared_package_name() {
    let directory = workspace(&["application"]);
    package(
        directory.path(),
        "application",
        "application-package",
        "[dependencies]\nui={package='fixture-package',path='../nested/ui-directory'}\n",
    );
    let package = package(directory.path(), "nested/ui-directory", "fixture-package", "");
    write(&package.join("examples/fixture-example.rs"), "fn main() {}\n");
    let mut targets = one(target("cargo-example", "example", "fixture-example"));
    hydrate_workspace(directory.path(), &mut targets).unwrap();
    assert_eq!(
        Path::new(targets["fixture-target"].project.as_deref().unwrap()),
        Path::new("nested/ui-directory/Cargo.toml")
    );
}

#[test]
fn derived_features_are_validated_after_loading_metadata() {
    let directory = workspace(&["package"]);
    let package = package(
        directory.path(),
        "package",
        "fixture-package",
        "[features]\nbenchmark=[]\n",
    );
    write(&package.join("benches/fixture-bench.rs"), "fn main() {}\n");
    let workspace = CargoWorkspace::load(directory.path()).unwrap();
    for (features, is_duplicate) in [
        (vec!["missing"], false),
        (vec!["benchmark", "benchmark"], true),
    ] {
        let mut workspace = workspace.clone();
        workspace
            .packages
            .get_mut("fixture-package")
            .unwrap()
            .targets
            .iter_mut()
            .find(|target| target.kind.contains(&TargetKind::Bench))
            .unwrap()
            .required_features = features.into_iter().map(str::to_owned).collect();
        let mut targets = one(target("cargo-instructions", "bench", "fixture-bench"));
        let error = hydrate(directory.path(), &workspace, &mut targets).unwrap_err();
        if is_duplicate {
            assert!(
                matches!(
                    &error,
                    CargoRegistryError::DuplicateRequiredFeature {
                        target_id,
                        workload,
                        feature,
                        manifest,
                    } if target_id == "fixture-target"
                        && workload == "fixture-bench"
                        && feature == "benchmark"
                        && manifest.ends_with("Cargo.toml")
                ),
                "{error}"
            );
        } else {
            assert!(
                matches!(
                    &error,
                    CargoRegistryError::UnknownRequiredFeature {
                        target_id,
                        workload,
                        feature,
                        manifest,
                    } if target_id == "fixture-target"
                        && workload == "fixture-bench"
                        && feature == "missing"
                        && manifest.ends_with("Cargo.toml")
                ),
                "{error}"
            );
        }
    }
}

#[test]
fn invalid_package_manifests_return_context_instead_of_panicking() {
    let directory = workspace(&["missing-package"]);
    write(&directory.path().join("missing-package/Cargo.toml"), "[workspace]\n");
    let error = CargoWorkspace::load(directory.path()).unwrap_err();
    assert!(
        matches!(
            &error,
            CargoRegistryError::WorkspaceMetadata {
                manifest,
                source: acacia_dev_support::WorkspaceMetadataError::NonZeroExit { .. },
            } if manifest == &directory.path().join("Cargo.toml")
        ),
        "{error}"
    );
}

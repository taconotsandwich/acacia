use super::*;

/// The discovery entry points take a whole bench target — its root file plus
/// the module files it declares — so a single-source case is one parsed file.
fn parsed(source: &str) -> Vec<syn::File> {
    vec![syn::parse_file(source).expect("parse benchmark source fixture")]
}

#[test]
fn discovers_single_and_parameterized_cases() {
    let source = r#"
            fn bench(group: &mut Group) {
                acacia_benchmark_support::criterion_case!(
                    group,
                    "core.single",
                    |b| b.iter(|| run()),
                );
                acacia_benchmark_support::criterion_parameterized_cases!(
                    group,
                    [("core.small", 1usize), ("core.large", 100usize)],
                    |b, value| b.iter(|| run_with(value)),
                );
            }
        "#;
    assert_eq!(
        discover_cases(&parsed(source)).unwrap(),
        BTreeSet::from([
            "core.large".to_string(),
            "core.single".to_string(),
            "core.small".to_string(),
        ])
    );
}

#[test]
fn rejects_direct_or_duplicate_registration() {
    let direct = "fn bench(group: &mut Group) { group.bench_function(\"core.case\", run); }";
    assert!(discover_cases(&parsed(direct)).unwrap_err().contains("bypasses"));

    let duplicate = r#"
            fn bench(group: &mut Group) {
                acacia_benchmark_support::criterion_case!(group, "core.case", run);
                acacia_benchmark_support::criterion_case!(group, "core.case", run);
            }
        "#;
    assert!(
        discover_cases(&parsed(duplicate))
            .unwrap_err()
            .contains("more than once")
    );
}

#[test]
fn rejects_registration_inside_a_case_declaration() {
    let nested = r#"
            fn bench(group: &mut Group) {
                acacia_benchmark_support::criterion_case!(
                    group,
                    "core.case",
                    |b| b.iter(|| inner.bench_function("core.inner", run)),
                );
            }
        "#;
    let error = discover_cases(&parsed(nested)).unwrap_err();
    assert!(
        error.contains("direct Criterion registration 'bench_function' inside a case declaration is not allowed"),
        "{error}"
    );
}

#[test]
fn discovers_exact_required_and_consumed_samples() {
    let source = r#"
            fn bench() {
                let samples = BenchmarkSamples::require(&["sample-2d-minimal", "sample-3d-minimal"])
                    .unwrap();
                let seed_2d = samples.workload_seed("sample-2d-minimal").unwrap();
                let seed_3d = samples.workload_seed("sample-3d-minimal").unwrap();
                run(seed_2d, seed_3d);
            }
        "#;
    let contract = discover_sample_contract(&parsed(source)).unwrap();
    assert_eq!(contract.required, ["sample-2d-minimal", "sample-3d-minimal"]);
    assert_eq!(
        contract.consumed,
        BTreeSet::from(["sample-2d-minimal".to_string(), "sample-3d-minimal".to_string()])
    );
}

fn discovery_workspace() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    fs::write(
        directory.path().join("Cargo.toml"),
        "[workspace]\nresolver='3'\nmembers=['nested/*']\n",
    )
    .unwrap();
    let package = directory.path().join("nested/unrelated-directory");
    fs::create_dir_all(package.join("src")).unwrap();
    fs::write(
        package.join("Cargo.toml"),
        "[package]\nname='discovery-package'\nversion='0.1.0'\nedition='2024'\n[[bench]]\nname='custom-bench'\npath='workloads/custom.rs'\nharness=false\n",
    )
    .unwrap();
    fs::write(package.join("src/lib.rs"), "").unwrap();
    for path in [
        "benches/automatic.rs",
        "benches/multifile/main.rs",
        "workloads/custom.rs",
        "examples/automatic.rs",
    ] {
        let path = package.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "fn main() {}\n").unwrap();
    }
    directory
}

#[test]
fn discovery_checks_metadata_benches_in_glob_members_and_custom_locations() {
    let directory = discovery_workspace();
    let workspace = CargoWorkspace::load(directory.path()).unwrap();
    let registered = workspace
        .packages
        .values()
        .flat_map(|package| &package.targets)
        .filter(|target| target.kind.contains(&TargetKind::Bench))
        .map(|target| target.src_path.clone().into_std_path_buf())
        .collect::<BTreeSet<_>>();
    assert_eq!(registered.len(), 3);
    validate_rust_discovery(&workspace, &registered).unwrap();

    for missing in &registered {
        let mut incomplete = registered.clone();
        incomplete.remove(missing);
        let error = validate_rust_discovery(&workspace, &incomplete).unwrap_err();
        assert!(error.contains("discovery-package"), "{error}");
        assert!(error.contains("not classified"), "{error}");
        assert!(error.contains(&missing.display().to_string()), "{error}");
    }
}

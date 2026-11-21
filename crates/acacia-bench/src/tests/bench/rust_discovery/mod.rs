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
    assert!(
        discover_cases(&parsed(direct))
            .unwrap_err()
            .contains("bypasses")
    );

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
    assert_eq!(
        contract.required,
        ["sample-2d-minimal", "sample-3d-minimal"]
    );
    assert_eq!(
        contract.consumed,
        BTreeSet::from([
            "sample-2d-minimal".to_string(),
            "sample-3d-minimal".to_string()
        ])
    );
}

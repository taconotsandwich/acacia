use std::collections::HashMap;

use acacia_benchmark_support::criterion_case;
use acacia_pkg::dependency::PackageDependency;
use acacia_pkg::error::PkgError;
use acacia_pkg::local_overrides::LocalOverrides;
use acacia_pkg::resolver::{InMemoryProvider, Resolver};
use criterion::{Criterion, criterion_main};
use semver::Version;

fn registry_dependency(version: &str) -> PackageDependency {
    PackageDependency::Registry {
        version: version.to_string(),
    }
}

fn benchmark_suite(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["sample-core"])
        .expect("core sample must be valid before package resolver benchmarks run");
    let sample_seed = samples.workload_seed("sample-core").unwrap();
    let package_a = format!("A{:x}", sample_seed & 0xffff);
    let package_b = format!("B{:x}", sample_seed & 0xffff);

    let mut provider = InMemoryProvider::new();
    provider.add_package(
        &package_a,
        Version::new(1, 0, 0),
        "a100",
        "src",
        vec![(package_b.clone(), registry_dependency("=1.0.0"))],
        Some(">=0.1.0"),
    );
    provider.add_package(
        &package_b,
        Version::new(1, 0, 0),
        "b100",
        "src",
        vec![(package_a.clone(), registry_dependency("=1.0.0"))],
        Some(">=0.1.0"),
    );
    let overrides = LocalOverrides::default();
    let resolver = Resolver::new(&provider, Version::new(0, 1, 0), &overrides);
    let dependencies = HashMap::from([(package_a, registry_dependency("=1.0.0"))]);

    criterion_case!(c, "package-resolver.cycle-detection", |b| {
        b.iter(|| {
            let error = resolver
                .resolve(std::hint::black_box(&dependencies))
                .expect_err("cyclic fixture must be rejected");
            assert!(matches!(error, PkgError::CircularDependency { .. }));
        });
    });
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);

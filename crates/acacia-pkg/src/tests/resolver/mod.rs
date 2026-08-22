use super::*;
use crate::dependency::PackageDependency;

fn git_dep(url: &str, tag: &str) -> PackageDependency {
    PackageDependency::GitTag {
        git: url.to_string(),
        tag: tag.to_string(),
    }
}

fn registry_dep(version: &str) -> PackageDependency {
    PackageDependency::Registry {
        version: version.to_string(),
    }
}

#[test]
fn diamond_dependency_resolves_to_one_entry() {
    let mut provider = InMemoryProvider::new();
    // D: available at 1.5.0 and 1.8.0
    provider.add_package(
        "D",
        Version::new(1, 5, 0),
        "d150",
        "git+https://example.com/D?tag=v1.5.0",
        vec![],
        Some(">=0.1.0"),
    );
    provider.add_package(
        "D",
        Version::new(1, 8, 0),
        "d180",
        "git+https://example.com/D?tag=v1.8.0",
        vec![],
        Some(">=0.1.0"),
    );
    // B depends on D >=1.0, <2.0
    provider.add_package(
        "B",
        Version::new(1, 0, 0),
        "b100",
        "git+https://example.com/B?tag=v1.0.0",
        vec![("D".into(), registry_dep(">=1.0.0, <2.0.0"))],
        Some(">=0.1.0"),
    );
    // C depends on D >=1.5, <2.0
    provider.add_package(
        "C",
        Version::new(1, 0, 0),
        "c100",
        "git+https://example.com/C?tag=v1.0.0",
        vec![("D".into(), registry_dep(">=1.5.0, <2.0.0"))],
        Some(">=0.1.0"),
    );

    let overrides = LocalOverrides::default();
    let resolver = Resolver::new(&provider, Version::new(0, 1, 0), &overrides);

    let mut deps = HashMap::new();
    deps.insert("B".into(), registry_dep("=1.0.0"));
    deps.insert("C".into(), registry_dep("=1.0.0"));

    let graph = resolver.resolve(&deps).unwrap();

    // D should appear exactly once
    let d_entries: Vec<_> = graph.entries.iter().filter(|e| e.name == "D").collect();
    assert_eq!(d_entries.len(), 1);
    // Should pick 1.8.0 (highest in intersection >=1.5, <2.0)
    assert_eq!(d_entries[0].version, Version::new(1, 8, 0));
}

#[test]
fn conflicting_ranges_produce_version_conflict() {
    let mut provider = InMemoryProvider::new();
    provider.add_package(
        "utils",
        Version::new(1, 0, 0),
        "u100",
        "src",
        vec![],
        Some(">=0.1.0"),
    );
    provider.add_package(
        "utils",
        Version::new(2, 0, 0),
        "u200",
        "src",
        vec![],
        Some(">=0.1.0"),
    );
    // A requires utils >=1.0, <2.0
    provider.add_package(
        "A",
        Version::new(1, 0, 0),
        "a100",
        "src",
        vec![("utils".into(), registry_dep(">=1.0.0, <2.0.0"))],
        Some(">=0.1.0"),
    );
    // B requires utils >=2.0
    provider.add_package(
        "B",
        Version::new(1, 0, 0),
        "b100",
        "src",
        vec![("utils".into(), registry_dep(">=2.0.0"))],
        Some(">=0.1.0"),
    );

    let overrides = LocalOverrides::default();
    let resolver = Resolver::new(&provider, Version::new(0, 1, 0), &overrides);

    let mut deps = HashMap::new();
    deps.insert("A".into(), registry_dep("=1.0.0"));
    deps.insert("B".into(), registry_dep("=1.0.0"));

    let result = resolver.resolve(&deps);
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(
        matches!(err, PkgError::VersionConflict { ref name, .. } if name == "utils"),
        "expected VersionConflict, got: {err}"
    );
}

#[test]
fn circular_dependency_detected() {
    let mut provider = InMemoryProvider::new();
    // A depends on B, B depends on A
    provider.add_package(
        "A",
        Version::new(1, 0, 0),
        "a100",
        "src",
        vec![("B".into(), registry_dep("=1.0.0"))],
        Some(">=0.1.0"),
    );
    provider.add_package(
        "B",
        Version::new(1, 0, 0),
        "b100",
        "src",
        vec![("A".into(), registry_dep("=1.0.0"))],
        Some(">=0.1.0"),
    );

    let overrides = LocalOverrides::default();
    let resolver = Resolver::new(&provider, Version::new(0, 1, 0), &overrides);

    let mut deps = HashMap::new();
    deps.insert("A".into(), registry_dep("=1.0.0"));

    let result = resolver.resolve(&deps);

    match result.unwrap_err() {
        PkgError::CircularDependency { path } => assert_eq!(path, ["A", "B", "A"]),
        error => panic!("expected CircularDependency, got: {error}"),
    }
}

#[test]
fn engine_incompatibility_rejected() {
    let mut provider = InMemoryProvider::new();
    provider.add_package(
        "pkg",
        Version::new(1, 0, 0),
        "p100",
        "src",
        vec![],
        Some(">=0.2.0"),
    );

    let overrides = LocalOverrides::default();
    let resolver = Resolver::new(&provider, Version::new(0, 1, 0), &overrides);

    let mut deps = HashMap::new();
    deps.insert("pkg".into(), registry_dep("=1.0.0"));

    let result = resolver.resolve(&deps);
    assert!(result.is_err());
    assert!(
        matches!(
            result.unwrap_err(),
            PkgError::IncompatibleEngine {
                ref name,
                ref constraint,
                ref project_version,
            } if name == "pkg" && constraint == ">=0.2.0" && project_version == "0.1.0"
        ),
        "expected IncompatibleEngine"
    );
}

#[test]
fn local_override_bypasses_resolution() {
    let provider = InMemoryProvider::new();
    let mut overrides = LocalOverrides::default();
    overrides
        .overrides
        .insert("pkg".into(), "../local-pkg".into());

    let resolver = Resolver::new(&provider, Version::new(0, 1, 0), &overrides);

    let mut deps = HashMap::new();
    deps.insert("pkg".into(), git_dep("https://example.com/pkg", "v1.0.0"));

    let graph = resolver.resolve(&deps).unwrap();
    assert_eq!(graph.entries.len(), 1);
    assert!(graph.entries[0].is_local);
    assert!(graph.entries[0].source.contains("../local-pkg"));
}

#[test]
fn path_dep_is_local() {
    let provider = InMemoryProvider::new();
    let overrides = LocalOverrides::default();
    let resolver = Resolver::new(&provider, Version::new(0, 1, 0), &overrides);

    let mut deps = HashMap::new();
    deps.insert(
        "local-pkg".into(),
        PackageDependency::Path {
            path: "../local-pkg".into(),
        },
    );

    let graph = resolver.resolve(&deps).unwrap();
    assert_eq!(graph.entries.len(), 1);
    assert!(graph.entries[0].is_local);
}

#[test]
fn selects_highest_version_in_range() {
    let mut provider = InMemoryProvider::new();
    provider.add_package(
        "pkg",
        Version::new(1, 0, 0),
        "p100",
        "src",
        vec![],
        Some(">=0.1.0"),
    );
    provider.add_package(
        "pkg",
        Version::new(1, 5, 0),
        "p150",
        "src",
        vec![],
        Some(">=0.1.0"),
    );
    provider.add_package(
        "pkg",
        Version::new(2, 0, 0),
        "p200",
        "src",
        vec![],
        Some(">=0.1.0"),
    );

    let overrides = LocalOverrides::default();
    let resolver = Resolver::new(&provider, Version::new(0, 1, 0), &overrides);

    let mut deps = HashMap::new();
    deps.insert("pkg".into(), registry_dep(">=1.0.0, <2.0.0"));

    let graph = resolver.resolve(&deps).unwrap();
    let entry = graph.find("pkg").unwrap();
    assert_eq!(entry.version, Version::new(1, 5, 0));
}

use std::collections::BTreeMap;
use std::path::PathBuf;

use acacia_bench::registry::{BenchmarkRegistry, BenchmarkTarget, Cases, Metric, MetricTable, Runner, TimingSource};
use cargo_metadata::{Dependency, DependencyKind, Package};

use super::*;
use crate::covering::{Use, dependents, managed, members};

fn strings<const N: usize>(items: [&str; N]) -> Vec<String> {
    items.into_iter().map(str::to_owned).collect()
}

fn dependency(name: &str, kind: DependencyKind, optional: bool, rename: Option<&str>) -> Dependency {
    serde_json::from_value(serde_json::json!({
        "name": name,
        "source": null,
        "req": "*",
        "kind": match kind {
            DependencyKind::Normal => serde_json::Value::Null,
            DependencyKind::Development => serde_json::Value::String("dev".to_owned()),
            DependencyKind::Build => serde_json::Value::String("build".to_owned()),
            _ => serde_json::Value::Null,
        },
        "rename": rename,
        "optional": optional,
        "uses_default_features": true,
        "features": [],
        "target": null,
        "path": format!("/repo/crates/{name}"),
    }))
    .unwrap()
}

fn package(name: &str, dependencies: Vec<Dependency>, features: &[(&str, &[&str])]) -> Package {
    let feature_map = features
        .iter()
        .map(|(key, values)| (key.to_string(), values.iter().map(|v| (*v).to_owned()).collect()))
        .collect::<BTreeMap<String, Vec<String>>>();
    serde_json::from_value(serde_json::json!({
        "name": name,
        "version": "0.1.0",
        "id": format!("path+file:///repo/crates/{name}#{name}@0.1.0"),
        "license": null,
        "license_file": null,
        "description": null,
        "source": null,
        "dependencies": dependencies,
        "targets": [],
        "features": feature_map,
        "manifest_path": format!("/repo/crates/{name}/Cargo.toml"),
        "metadata": null,
        "publish": null,
        "authors": [],
        "categories": [],
        "keywords": [],
        "readme": null,
        "repository": null,
        "homepage": null,
        "documentation": null,
        "edition": "2024",
        "links": null,
        "default_run": null,
        "rust_version": null
    }))
    .unwrap()
}

fn cargo_target(
    id: &str,
    runner: Runner,
    pkg: &str,
    features: &[&str],
    metric: &str,
    capabilities: &[&str],
    cases: &[&str],
) -> BenchmarkTarget {
    BenchmarkTarget {
        id: id.to_owned(),
        sets: vec!["core".to_owned()],
        runner,
        package: Some(pkg.to_owned()),
        bench: (runner != Runner::CargoExample).then(|| id.replace('-', "_")),
        example: (runner == Runner::CargoExample).then(|| id.replace('-', "_")),
        command: None,
        build: None,
        source: None,
        tools: BTreeMap::new(),
        features: features.iter().map(|f| (*f).to_owned()).collect(),
        package_features: BTreeMap::new(),
        args: Vec::new(),
        metrics: MetricTable::default(),
        project: None,
        filter: None,
        test_tag: None,
        test_ids: Vec::new(),
        samples: Vec::new(),
        capabilities: capabilities.iter().map(|c| (*c).to_owned()).collect(),
        cases: Cases::from(cases.iter().map(|c| (*c).to_owned()).collect::<Vec<_>>()),
        required_outputs: Vec::new(),
        metric: Metric::from(metric),
        case_metrics: BTreeMap::new(),
        fixtures: Vec::new(),
        prepare: false,
        timing_source: TimingSource::Host,
        bounds: Vec::new(),
    }
}

fn dotnet_target(id: &str, runner: Runner, project: &str, metric: &str) -> BenchmarkTarget {
    BenchmarkTarget {
        id: id.to_owned(),
        sets: vec!["scripting-cs".to_owned()],
        runner,
        package: None,
        bench: None,
        example: None,
        command: None,
        build: None,
        source: None,
        tools: BTreeMap::from([("dotnet".to_owned(), vec!["--info".to_owned()])]),
        features: Vec::new(),
        package_features: BTreeMap::new(),
        args: Vec::new(),
        metrics: MetricTable::default(),
        project: Some(project.to_owned()),
        filter: None,
        test_tag: None,
        test_ids: Vec::new(),
        samples: Vec::new(),
        capabilities: if runner.instructions() {
            vec!["linux-instructions".to_owned()]
        } else {
            Vec::new()
        },
        cases: Cases::from(vec![format!("{id}.case")]),
        required_outputs: Vec::new(),
        metric: Metric::from(metric),
        case_metrics: BTreeMap::new(),
        fixtures: Vec::new(),
        prepare: false,
        timing_source: TimingSource::Host,
        bounds: Vec::new(),
    }
}

fn command_target(id: &str, source: &str) -> BenchmarkTarget {
    BenchmarkTarget {
        id: id.to_owned(),
        sets: vec!["core".to_owned()],
        runner: Runner::Command,
        package: None,
        bench: None,
        example: None,
        command: Some(vec!["python3".to_owned(), "{output}/bench.py".to_owned()]),
        build: None,
        source: Some(source.to_owned()),
        tools: BTreeMap::new(),
        features: Vec::new(),
        package_features: BTreeMap::new(),
        args: Vec::new(),
        metrics: MetricTable::default(),
        project: None,
        filter: None,
        test_tag: None,
        test_ids: Vec::new(),
        samples: Vec::new(),
        capabilities: Vec::new(),
        cases: Cases::from(vec![format!("{id}.case")]),
        required_outputs: Vec::new(),
        metric: Metric::from("nanoseconds"),
        case_metrics: BTreeMap::new(),
        fixtures: Vec::new(),
        prepare: false,
        timing_source: TimingSource::Host,
        bounds: Vec::new(),
    }
}

struct FixtureWorld {
    targets: Vec<BenchmarkTarget>,
    packages: BTreeMap<String, Package>,
    members: Vec<(PathBuf, String)>,
    dependents: BTreeMap<String, BTreeMap<String, Use>>,
    projects: Vec<managed::Project>,
}

impl FixtureWorld {
    fn covering<const N: usize>(&self, paths: [&str; N]) -> BenchmarkCovering {
        covering_benchmarks(
            &self.targets,
            &self.packages,
            &self.members,
            &self.dependents,
            &self.projects,
            &strings(paths),
        )
        .unwrap()
    }
}

fn fixture_world() -> FixtureWorld {
    let packages = BTreeMap::from([
        ("crate-a".to_owned(), package("crate-a", vec![], &[])),
        ("crate-b".to_owned(), package("crate-b", vec![], &[])),
        ("crate-unused".to_owned(), package("crate-unused", vec![], &[])),
        (
            "crate-dev-dep".to_owned(),
            package(
                "crate-dev-dep",
                vec![dependency("crate-a", DependencyKind::Development, false, None)],
                &[],
            ),
        ),
        (
            "crate-integration".to_owned(),
            package(
                "crate-integration",
                vec![
                    dependency("crate-a", DependencyKind::Normal, true, None),
                    dependency("crate-b", DependencyKind::Normal, true, None),
                ],
                &[
                    ("default", &[]),
                    ("feat-a", &["dep:crate-a"]),
                    ("feat-b", &["dep:crate-b"]),
                    ("feat-both", &["feat-a", "feat-b"]),
                ],
            ),
        ),
    ]);
    let members = vec![
        (PathBuf::from("crates/crate-a"), "crate-a".to_owned()),
        (PathBuf::from("crates/crate-b"), "crate-b".to_owned()),
        (PathBuf::from("crates/crate-unused"), "crate-unused".to_owned()),
        (PathBuf::from("crates/crate-dev-dep"), "crate-dev-dep".to_owned()),
        (
            PathBuf::from("crates/crate-integration"),
            "crate-integration".to_owned(),
        ),
    ];
    let mut deps = BTreeMap::<String, BTreeMap<String, Use>>::new();
    for (dep, dependent, kind) in [
        ("crate-a", "crate-dev-dep", Use::Tests),
        ("crate-a", "crate-integration", Use::Code),
        ("crate-b", "crate-integration", Use::Code),
    ] {
        deps.entry(dep.to_owned())
            .or_default()
            .insert(dependent.to_owned(), kind);
    }
    let mut dotnet_cargo = cargo_target(
        "dotnet-bridge",
        Runner::CargoCallgrind,
        "crate-b",
        &[],
        "instructions",
        &["linux-instructions"],
        &["bridge.one"],
    );
    dotnet_cargo
        .tools
        .insert("dotnet".to_owned(), vec!["--info".to_owned()]);
    let targets = vec![
        cargo_target(
            "a-wall",
            Runner::CargoCriterion,
            "crate-a",
            &[],
            "nanoseconds",
            &[],
            &["a.wall"],
        ),
        cargo_target(
            "a-counted",
            Runner::CargoInstructions,
            "crate-a",
            &[],
            "instructions",
            &["linux-instructions"],
            &["a.one", "a.two"],
        ),
        cargo_target(
            "dev-dep-counted",
            Runner::CargoInstructions,
            "crate-dev-dep",
            &[],
            "instructions",
            &["linux-instructions"],
            &["dev.one"],
        ),
        cargo_target(
            "int-a-gpu",
            Runner::CargoCriterion,
            "crate-integration",
            &["feat-a"],
            "gpu-nanoseconds",
            &["gpu"],
            &["int.a"],
        ),
        cargo_target(
            "int-b-gpu",
            Runner::CargoCriterion,
            "crate-integration",
            &["feat-b"],
            "gpu-nanoseconds",
            &["gpu"],
            &["int.b"],
        ),
        cargo_target(
            "int-both-counted",
            Runner::CargoInstructions,
            "crate-integration",
            &["feat-both"],
            "instructions",
            &["linux-instructions", "gpu"],
            &["int.both"],
        ),
        dotnet_cargo,
        dotnet_target(
            "cs-timed",
            Runner::DotnetExample,
            "dotnet/Bench/Acacia.Bench.csproj",
            "nanoseconds",
        ),
        dotnet_target(
            "cs-counted",
            Runner::DotnetCallgrind,
            "dotnet/Bench/Acacia.Bench.csproj",
            "instructions",
        ),
        command_target("script-bench", "tools/script_bench"),
    ];
    let projects = vec![
        managed::Project {
            name: "Acacia.Engine".to_owned(),
            folder: PathBuf::from("dotnet/Engine"),
            links: Vec::new(),
            references: Vec::new(),
            library: true,
        },
        managed::Project {
            name: "Acacia.Bench".to_owned(),
            folder: PathBuf::from("dotnet/Bench"),
            links: Vec::new(),
            references: vec!["Acacia.Engine".to_owned()],
            library: false,
        },
        managed::Project {
            name: "Acacia.Lonely".to_owned(),
            folder: PathBuf::from("dotnet/Lonely"),
            links: Vec::new(),
            references: Vec::new(),
            library: false,
        },
    ];
    FixtureWorld {
        targets,
        packages,
        members,
        dependents: deps,
        projects,
    }
}

#[test]
fn selects_owned_and_feature_active_dependents_with_counted_first() {
    let world = fixture_world();
    let covered = world.covering(["crates/crate-a/src/lib.rs"]);
    let ids: Vec<&str> = covered.targets.iter().map(|t| t.id.as_str()).collect();
    // Counted first (direct `a-counted` before dependents `dev-dep-counted`, `int-both-counted`),
    // then non-counted (direct `a-wall` before dependent `int-a-gpu`).
    // `int-b-gpu` does not activate `dep:crate-a` and must be omitted.
    assert_eq!(
        ids,
        vec![
            "a-counted",
            "dev-dep-counted",
            "int-both-counted",
            "a-wall",
            "int-a-gpu"
        ]
    );
    assert!(covered.unowned.is_empty());
    assert!(covered.uncovered_members.is_empty());
    let commands: Vec<String> = covered.targets.iter().map(CoveredBenchmark::command).collect();
    assert_eq!(
        commands,
        vec![
            "just bench run a-counted",
            "just bench run dev-dep-counted",
            "just bench run int-both-counted",
            "just bench run a-wall",
            "just bench run int-a-gpu",
        ]
    );
}

#[test]
fn selects_managed_benchmarks_and_dotnet_cargo_targets_for_csharp_changes() {
    let world = fixture_world();
    let covered = world.covering(["dotnet/Engine/Math.cs"]);
    let ids: Vec<&str> = covered.targets.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, vec!["cs-counted", "dotnet-bridge", "cs-timed"]);
    assert!(covered.unowned.is_empty());
    assert!(covered.uncovered_projects.is_empty());
}

#[test]
fn selects_command_targets_by_source_and_reports_unowned_and_uncovered() {
    let world = fixture_world();
    let covered = world.covering([
        "tools/script_bench/run.py",
        "crates/crate-unused/src/lib.rs",
        "dotnet/Lonely/App.cs",
        "README.md",
    ]);
    let ids: Vec<&str> = covered.targets.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, vec!["script-bench"]);
    assert_eq!(covered.unowned, vec!["README.md"]);
    assert_eq!(covered.uncovered_members, vec!["crate-unused"]);
    assert_eq!(covered.uncovered_projects, vec!["Acacia.Lonely"]);
}

#[test]
fn parses_cli_arguments_and_rejects_mixing_base_and_paths() {
    assert_eq!(
        parse_args(&[]).unwrap(),
        CoveringArgs::Git {
            base: "main".to_owned()
        }
    );
    assert_eq!(
        parse_args(&strings(["HEAD~1"])).unwrap(),
        CoveringArgs::Git {
            base: "HEAD~1".to_owned()
        }
    );
    assert_eq!(
        parse_args(&strings([
            "--path",
            "crates/a/src/lib.rs",
            "--path=crates/b/src/lib.rs"
        ]))
        .unwrap(),
        CoveringArgs::Paths(strings(["crates/a/src/lib.rs", "crates/b/src/lib.rs"]))
    );
    assert_eq!(parse_args(&strings(["--help"])).unwrap(), CoveringArgs::Help);
    assert!(parse_args(&strings(["main", "--path", "crates/a/src/lib.rs"])).is_err());
    assert!(parse_args(&strings(["--path", "  "])).is_err());
    assert!(parse_args(&strings(["--unknown"])).is_err());
}

#[test]
fn formats_target_and_command_lines_with_counts() {
    let world = fixture_world();
    let covered = world.covering(["crates/crate-a/src/lib.rs"]);
    let lines = format_lines(&covered);
    assert_eq!(
        lines.first().map(String::as_str),
        Some("TARGET\tcounted\ta-counted\tcargo-instructions\t2 cases\tcapabilities=linux-instructions")
    );
    assert!(lines.contains(&"COMMAND\tjust bench run a-counted".to_owned()));
    assert_eq!(lines.last().map(String::as_str), Some("5 targets (3 counted, 2 other)"));
}

#[test]
fn workspace_light2d_change_selects_only_light2d_targets_counted_first() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let metadata = acacia_dev_support::workspace_metadata(&root).unwrap();
    let registry = BenchmarkRegistry::load(&root).unwrap();
    let members = members(&root, &metadata).unwrap();
    let deps = dependents(&metadata);
    let projects = managed::projects(&root, &members).unwrap();
    let targets: Vec<BenchmarkTarget> = registry.targets.values().cloned().collect();
    let covered = covering_benchmarks(
        &targets,
        &registry.cargo.packages,
        &members,
        &deps,
        &projects,
        &strings(["crates/acacia-light2d/src/lib.rs"]),
    )
    .unwrap();
    let ids: Vec<&str> = covered.targets.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, vec!["light2d-frame-prep", "light2d-pass-costs"]);
    assert!(covered.targets[0].counted);
    assert!(!covered.targets[1].counted);
}

#[test]
fn workspace_csharp_engine_change_lists_counted_managed_targets_before_timed() {
    let root = acacia_dev_support::workspace_root().unwrap();
    let metadata = acacia_dev_support::workspace_metadata(&root).unwrap();
    let registry = BenchmarkRegistry::load(&root).unwrap();
    let members = members(&root, &metadata).unwrap();
    let deps = dependents(&metadata);
    let projects = managed::projects(&root, &members).unwrap();
    let targets: Vec<BenchmarkTarget> = registry.targets.values().cloned().collect();
    let covered = covering_benchmarks(
        &targets,
        &registry.cargo.packages,
        &members,
        &deps,
        &projects,
        &strings(["dotnet/Acacia/Engine/Networking/JoinTicketReplayCache.cs"]),
    )
    .unwrap();
    let ids: Vec<&str> = covered.targets.iter().map(|t| t.id.as_str()).collect();
    assert!(ids.contains(&"network-replay-cache"), "{ids:?}");
    assert!(ids.contains(&"scripting-cs-managed"), "{ids:?}");
    assert!(ids.contains(&"managed-network-close"), "{ids:?}");
    let first_non_counted = covered
        .targets
        .iter()
        .position(|target| !target.counted)
        .unwrap_or(covered.targets.len());
    assert!(
        covered.targets[..first_non_counted].iter().all(|target| target.counted),
        "all counted targets must precede non-counted targets"
    );
    assert!(
        covered.targets[first_non_counted..]
            .iter()
            .all(|target| !target.counted),
        "no counted target may follow a non-counted target"
    );
}

#[test]
fn scoped_host_target_requiring_extra_package_prints_engine_profile_command() {
    let packages = BTreeMap::from([(
        "acacia-editor-app".to_owned(),
        package("acacia-editor-app", vec![], &[("editor-package-acacia-audio", &[])]),
    )]);
    let members = vec![(
        PathBuf::from("crates/acacia-editor-app"),
        "acacia-editor-app".to_owned(),
    )];
    let targets = vec![cargo_target(
        "editor-audio-sample",
        Runner::CargoExample,
        "acacia-editor-app",
        &["editor-package-acacia-audio"],
        "nanoseconds",
        &[],
        &["editor.audio"],
    )];
    let covered = covering_benchmarks(
        &targets,
        &packages,
        &members,
        &BTreeMap::new(),
        &[],
        &strings(["crates/acacia-editor-app/src/main.rs"]),
    )
    .unwrap();
    assert_eq!(covered.targets.len(), 1);
    assert_eq!(
        covered.targets[0].command(),
        "just bench run editor-audio-sample --engine-profile acacia-audio"
    );
}

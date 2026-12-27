use super::*;

#[test]
fn repository_discovery_rejects_unregistered_sources_projects_and_cases() {
    let root = tempfile::tempdir().unwrap();
    let registered_directory = root.path().join("dotnet/Registered");
    fs::create_dir_all(registered_directory.join("Nested")).unwrap();
    let registered_project = registered_directory.join("Registered.csproj");
    fs::write(
        &registered_project,
        r#"<Project><PackageReference Include="BenchmarkDotNet" /></Project>"#,
    )
    .unwrap();
    fs::write(
        registered_directory.join("Registered.cs"),
        benchmark_source("RegisteredBenchmarks", "core.registered"),
    )
    .unwrap();
    let projects = BTreeSet::from([registered_project]);
    let mut contracts = vec![contract("registered", "RegisteredBenchmarks", "core.registered")];
    validate_managed_discovery(root.path(), &projects, &contracts).unwrap();

    for directory in ["caches/archive", "builds/export"] {
        let generated_directory = root.path().join(directory);
        fs::create_dir_all(&generated_directory).unwrap();
        fs::copy(
            registered_directory.join("Registered.csproj"),
            generated_directory.join("Registered.csproj"),
        )
        .unwrap();
        fs::copy(
            registered_directory.join("Registered.cs"),
            generated_directory.join("Registered.cs"),
        )
        .unwrap();
    }
    validate_managed_discovery(root.path(), &projects, &contracts).unwrap();

    let linked_worktree = root.path().join("linked-worktree");
    fs::create_dir_all(&linked_worktree).unwrap();
    fs::write(linked_worktree.join(".git"), "gitdir: elsewhere").unwrap();
    fs::write(
        linked_worktree.join("Ignored.cs"),
        benchmark_source("IgnoredBenchmarks", "core.ignored"),
    )
    .unwrap();
    validate_managed_discovery(root.path(), &projects, &contracts).unwrap();

    fs::write(
        registered_directory.join("Nested/Unregistered.cs"),
        benchmark_source("UnregisteredBenchmarks", "core.unregistered"),
    )
    .unwrap();
    let error = validate_managed_discovery(root.path(), &projects, &contracts).unwrap_err();
    assert!(error.contains("UnregisteredBenchmarks"), "{error}");
    contracts.push(contract("unregistered", "UnregisteredBenchmarks", "core.unregistered"));
    validate_managed_discovery(root.path(), &projects, &contracts).unwrap();

    contracts[0].cases = BTreeSet::from(["core.changed".to_string()]);
    let error = validate_managed_discovery(root.path(), &projects, &contracts).unwrap_err();
    assert!(error.contains("core.registered"), "{error}");

    let unregistered_project = root.path().join("elsewhere/Benchmarks.csproj");
    fs::create_dir_all(unregistered_project.parent().unwrap()).unwrap();
    fs::write(
        &unregistered_project,
        r#"<Project><PackageReference Include="BenchmarkDotNet" /></Project>"#,
    )
    .unwrap();
    let error = validate_managed_discovery(root.path(), &projects, &contracts).unwrap_err();
    assert!(error.contains("Benchmarks.csproj"), "{error}");
}

#[test]
fn checkout_root_local_directory_is_ignored_but_nested_local_directories_are_not() {
    let root = tempfile::tempdir().unwrap();
    let registered_directory = root.path().join("dotnet/Registered");
    fs::create_dir_all(&registered_directory).unwrap();
    let registered_project = registered_directory.join("Registered.csproj");
    fs::write(
        &registered_project,
        r#"<Project><PackageReference Include="BenchmarkDotNet" /></Project>"#,
    )
    .unwrap();
    fs::write(
        registered_directory.join("Registered.cs"),
        benchmark_source("RegisteredBenchmarks", "core.registered"),
    )
    .unwrap();
    let projects = BTreeSet::from([registered_project]);
    let contracts = vec![contract("registered", "RegisteredBenchmarks", "core.registered")];

    let root_local = root.path().join("local/tools/nested");
    fs::create_dir_all(&root_local).unwrap();
    fs::write(
        root_local.join("Fetched.csproj"),
        r#"<Project><PackageReference Include="BenchmarkDotNet" /></Project>"#,
    )
    .unwrap();
    fs::write(
        root_local.join("Fetched.cs"),
        benchmark_source("FetchedBenchmarks", "core.fetched"),
    )
    .unwrap();
    validate_managed_discovery(root.path(), &projects, &contracts).unwrap();

    let nested_local = registered_directory.join("local");
    fs::create_dir_all(&nested_local).unwrap();
    fs::write(
        nested_local.join("LocalBench.cs"),
        benchmark_source("LocalBenchmarks", "core.local"),
    )
    .unwrap();
    let error = validate_managed_discovery(root.path(), &projects, &contracts).unwrap_err();
    assert!(error.contains("LocalBenchmarks"), "{error}");
}

#[test]
fn full_registry_check_rejects_unregistered_managed_classes_and_renamed_cases() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let sample = root.join("samples/sample-core");
    fs::create_dir_all(&sample).unwrap();
    fs::write(sample.join("acacia.toml"), "[project]\nname = \"sample-core\"\n").unwrap();
    let project = root.join("dotnet/Registered");
    fs::create_dir_all(&project).unwrap();
    fs::write(
        project.join("Registered.csproj"),
        r#"<Project><PackageReference Include="BenchmarkDotNet" /></Project>"#,
    )
    .unwrap();
    let program = project.join("Registered.cs");
    fs::write(&program, benchmark_source("RegisteredBenchmarks", "core.registered")).unwrap();
    fs::write(
        root.join("benchmarks.toml"),
        crate::test_support::registry_text(
            r#"
                sets = ["managed"]
                [[targets]]
                id = "managed-case"
                sets = ["managed"]
                runner = "dotnet-callgrind"
                project = "dotnet/Registered/Registered.csproj"
                filter = "*RegisteredBenchmarks*"
                metric = "instructions"
                cases = ["core.registered"]
                samples = ["sample-core"]
            "#,
        )
        .unwrap(),
    )
    .unwrap();
    super::super::load(root).unwrap();

    let unregistered = project.join("Unregistered.cs");
    fs::write(
        &unregistered,
        benchmark_source("UnregisteredBenchmarks", "core.unregistered"),
    )
    .unwrap();
    let error = super::super::load(root).unwrap_err();
    assert!(error.contains("UnregisteredBenchmarks"), "{error}");

    fs::remove_file(unregistered).unwrap();
    fs::write(&program, benchmark_source("RegisteredBenchmarks", "core.renamed")).unwrap();
    let error = super::super::load(root).unwrap_err();
    assert!(error.contains("core.renamed"), "{error}");
    assert!(error.contains("core.registered"), "{error}");
}

#[test]
fn managed_cases_reject_hidden_parameter_expansion() {
    let source = r#"
            public class ParameterBenchmarks
            {
                [Params(1, 100)]
                public int Count { get; set; }

                [Benchmark(Description = "core.parameter")]
                public void Run() => BenchmarkSamples.Require("sample-core");
            }
        "#;
    let error = benchmark_cases(source).unwrap_err();
    assert!(error.contains("one described method per case"), "{error}");
}

#[test]
fn managed_sample_contract_requires_exact_retained_seed_inputs() {
    let source = benchmark_source("ManagedBenchmarks", "core.managed");
    assert_eq!(required_samples(&source).unwrap(), ["sample-core"]);
    assert_eq!(workload_samples(&source).unwrap(), ["sample-core"]);

    let wrong = source.replacen(
        "WorkloadSeed(\"sample-core\")",
        "WorkloadSeed(\"sample-3d-minimal\")",
        1,
    );
    assert_ne!(required_samples(&wrong).unwrap(), workload_samples(&wrong).unwrap());

    let discarded = source.replacen(
        "BenchmarkFixture fixture = BenchmarkSamples.Require(\"sample-core\")",
        "_ = BenchmarkSamples.Require(\"sample-core\")",
        1,
    );
    assert!(required_samples(&discarded).is_err());
}

fn contract(target: &str, class: &str, case: &str) -> ManagedTargetContract {
    ManagedTargetContract {
        id: target.to_string(),
        classes: BTreeSet::from([class.to_string()]),
        cases: BTreeSet::from([case.to_string()]),
        samples: vec!["sample-core".to_string()],
    }
}

fn benchmark_source(class: &str, case: &str) -> String {
    format!(
        "public sealed class {class}\n{{\n    private ulong _seed;\n    public void Setup() {{ BenchmarkFixture fixture = BenchmarkSamples.Require(\"sample-core\"); _seed = fixture.WorkloadSeed(\"sample-core\"); }}\n    [Benchmark(Description = \"{case}\")]\n    public ulong Run() => _seed;\n}}\n"
    )
}

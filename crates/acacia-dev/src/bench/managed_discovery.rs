use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

const IGNORED_DIRECTORIES: [&str; 5] = [".git", "bin", "node_modules", "obj", "target"];

#[derive(Debug)]
pub(super) struct ManagedTargetContract {
    pub(super) id: String,
    pub(super) classes: BTreeSet<String>,
    pub(super) cases: BTreeSet<String>,
    pub(super) samples: Vec<String>,
}

#[derive(Debug, Default)]
struct ManagedDiscovery {
    projects: BTreeSet<PathBuf>,
    classes: BTreeMap<String, ManagedClass>,
}

#[derive(Debug)]
struct ManagedClass {
    cases: BTreeSet<String>,
    samples: Vec<String>,
}

pub(super) fn validate_managed_discovery(
    root: &Path,
    registered_projects: &BTreeSet<PathBuf>,
    contracts: &[ManagedTargetContract],
) -> Result<(), String> {
    let discovered = discover_managed_benchmarks(root)?;
    if &discovered.projects != registered_projects {
        return Err(format!(
            "managed benchmark projects do not match registry: registered={registered_projects:?}, discovered={:?}",
            discovered.projects
        ));
    }

    let mut registered_classes = BTreeSet::new();
    for contract in contracts {
        for class in &contract.classes {
            if !registered_classes.insert(class.clone()) {
                return Err(format!(
                    "managed benchmark class '{class}' is selected by more than one target"
                ));
            }
        }
        let mut discovered_cases = BTreeSet::new();
        for class in &contract.classes {
            let discovered_class = discovered.classes.get(class).ok_or_else(|| {
                format!(
                    "managed benchmark target '{}' selects undiscovered class '{class}'",
                    contract.id
                )
            })?;
            if discovered_class.samples != contract.samples {
                return Err(format!(
                    "managed benchmark samples do not match registry for class '{class}': registered={:?}, discovered={:?}",
                    contract.samples, discovered_class.samples
                ));
            }
            discovered_cases.extend(discovered_class.cases.iter().cloned());
        }
        if discovered_cases != contract.cases {
            return Err(format!(
                "managed benchmark cases do not match registry for target '{}': registered={:?}, discovered={discovered_cases:?}",
                contract.id, contract.cases
            ));
        }
    }

    let discovered_classes = discovered.classes.keys().cloned().collect::<BTreeSet<_>>();
    if discovered_classes != registered_classes {
        return Err(format!(
            "managed benchmark filters do not match discovered classes: registered={registered_classes:?}, discovered={discovered_classes:?}"
        ));
    }
    Ok(())
}

fn discover_managed_benchmarks(root: &Path) -> Result<ManagedDiscovery, String> {
    let mut discovery = ManagedDiscovery::default();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).map_err(|err| {
            format!(
                "read managed benchmark discovery directory {}: {err}",
                directory.display()
            )
        })? {
            let entry = entry.map_err(|err| {
                format!(
                    "read managed benchmark discovery entry in {}: {err}",
                    directory.display()
                )
            })?;
            let path = entry.path();
            let file_type = entry.file_type().map_err(|err| {
                format!(
                    "read managed benchmark discovery file type {}: {err}",
                    path.display()
                )
            })?;
            if file_type.is_dir() {
                if !is_ignored_directory(&path) {
                    pending.push(path);
                }
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            match path.extension().and_then(|value| value.to_str()) {
                Some("csproj") => discover_project(&path, &mut discovery)?,
                Some("cs") => discover_source(&path, &mut discovery)?,
                _ => {}
            }
        }
    }
    Ok(discovery)
}

fn is_ignored_directory(path: &Path) -> bool {
    path.file_name()
        .and_then(|value| value.to_str())
        .is_some_and(|name| IGNORED_DIRECTORIES.contains(&name))
        || path.join(".git").exists()
}

fn discover_project(path: &Path, discovery: &mut ManagedDiscovery) -> Result<(), String> {
    let source = read_source(path)?;
    if source.contains("BenchmarkDotNet") {
        discovery.projects.insert(path.to_path_buf());
    }
    Ok(())
}

fn discover_source(path: &Path, discovery: &mut ManagedDiscovery) -> Result<(), String> {
    let source = read_source(path)?;
    if !source.lines().map(str::trim).any(is_benchmark_candidate) {
        return Ok(());
    }
    let classes = public_classes(&source);
    if classes.len() != 1 {
        return Err(format!(
            "managed benchmark source {} must contain exactly one public benchmark class",
            path.display()
        ));
    }
    let class = classes.into_iter().next().expect("one benchmark class");
    let cases = benchmark_cases(&source).map_err(|err| {
        format!(
            "validate managed benchmark source {}: {err}",
            path.display()
        )
    })?;
    let samples = required_samples(&source).map_err(|err| {
        format!(
            "validate managed benchmark source {}: {err}",
            path.display()
        )
    })?;
    let consumed = workload_samples(&source).map_err(|err| {
        format!(
            "validate managed benchmark source {}: {err}",
            path.display()
        )
    })?;
    if consumed != samples {
        return Err(format!(
            "managed benchmark consumed samples do not match required samples in {}: required={samples:?}, consumed={consumed:?}",
            path.display()
        ));
    }
    if discovery
        .classes
        .insert(class.clone(), ManagedClass { cases, samples })
        .is_some()
    {
        return Err(format!(
            "managed benchmark class '{class}' is declared by more than one source"
        ));
    }
    Ok(())
}

fn required_samples(source: &str) -> Result<Vec<String>, String> {
    const CALL: &str = "BenchmarkSamples.Require(";
    let mut discovered = Vec::new();
    for line in source.lines() {
        let Some(call_start) = line.find(CALL) else {
            continue;
        };
        if !discovered.is_empty() || line[call_start + CALL.len()..].contains(CALL) {
            return Err("BenchmarkSamples.Require must be called exactly once".to_string());
        }
        let assignment = line[..call_start].trim_end();
        if !assignment.contains('=') || assignment.ends_with("_ =") {
            return Err(
                "BenchmarkSamples.Require result must be retained as workload input".to_string(),
            );
        }
        let arguments = &line[call_start + CALL.len()..];
        let close = arguments.find(')').ok_or_else(|| {
            "BenchmarkSamples.Require must use literal sample arguments on one line".to_string()
        })?;
        let values = arguments[..close]
            .split(',')
            .map(str::trim)
            .map(|value| {
                value
                    .strip_prefix('"')
                    .and_then(|value| value.strip_suffix('"'))
                    .filter(|value| !value.is_empty())
                    .map(str::to_string)
                    .ok_or_else(|| {
                        "BenchmarkSamples.Require arguments must be string literals".to_string()
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        if values.is_empty() {
            return Err("BenchmarkSamples.Require must name at least one sample".to_string());
        }
        discovered.push(values);
    }
    if discovered.len() != 1 {
        return Err("BenchmarkSamples.Require must be called exactly once".to_string());
    }
    Ok(discovered.pop().expect("one required-sample call"))
}

fn workload_samples(source: &str) -> Result<Vec<String>, String> {
    const CALL: &str = ".WorkloadSeed(";
    let mut samples = Vec::new();
    let mut unique = BTreeSet::new();
    for line in source.lines() {
        let mut remaining = line;
        while let Some(call_start) = remaining.find(CALL) {
            let arguments = &remaining[call_start + CALL.len()..];
            let close = arguments.find(')').ok_or_else(|| {
                "WorkloadSeed must use one literal sample argument on one line".to_string()
            })?;
            let value = arguments[..close]
                .trim()
                .strip_prefix('"')
                .and_then(|value| value.strip_suffix('"'))
                .filter(|value| !value.is_empty())
                .ok_or_else(|| "WorkloadSeed must use one literal sample argument".to_string())?
                .to_string();
            if !unique.insert(value.clone()) {
                return Err(format!(
                    "managed benchmark consumes sample '{value}' more than once"
                ));
            }
            samples.push(value);
            remaining = &arguments[close + 1..];
        }
    }
    if samples.is_empty() {
        return Err("managed benchmark must consume every required sample seed".to_string());
    }
    Ok(samples)
}

fn read_source(path: &Path) -> Result<String, String> {
    fs::read_to_string(path)
        .map_err(|err| format!("read managed benchmark source {}: {err}", path.display()))
}

fn benchmark_cases(source: &str) -> Result<BTreeSet<String>, String> {
    let mut cases = BTreeSet::new();
    for line in source.lines().map(str::trim) {
        if line.starts_with("[Params")
            || line.starts_with("[Arguments")
            || line.starts_with("[GenericTypeArguments")
        {
            return Err(
                "managed benchmark parameter expansion must use one described method per case"
                    .to_string(),
            );
        }
        if is_benchmark_candidate(line) {
            let id = parse_benchmark_case(line)?;
            if !cases.insert(id.clone()) {
                return Err(format!(
                    "managed benchmark case '{id}' is declared more than once"
                ));
            }
        }
    }
    if cases.is_empty() {
        return Err("managed benchmark source has no declared cases".to_string());
    }
    Ok(cases)
}

fn parse_benchmark_case(line: &str) -> Result<String, String> {
    let invalid = || "benchmark attribute must declare one literal Description case id".to_string();
    let value = line
        .strip_prefix("[Benchmark(Description = \"")
        .ok_or_else(&invalid)?;
    let (id, suffix) = value.split_once('"').ok_or_else(&invalid)?;
    let valid_suffix = suffix == ")]" || (suffix.starts_with(", ") && suffix.ends_with(")]"));
    if id.is_empty() || !valid_suffix {
        return Err(invalid());
    }
    Ok(id.to_string())
}

fn is_benchmark_candidate(line: &str) -> bool {
    line.starts_with("[Benchmark")
}

fn public_classes(source: &str) -> BTreeSet<String> {
    let mut classes = BTreeSet::new();
    for line in source.lines().map(str::trim) {
        let tokens = line
            .split(|character: char| {
                character.is_whitespace() || matches!(character, '{' | ':' | '<')
            })
            .filter(|token| !token.is_empty())
            .collect::<Vec<_>>();
        if tokens.first() != Some(&"public") {
            continue;
        }
        let Some(class_index) = tokens.iter().position(|token| *token == "class") else {
            continue;
        };
        if let Some(class) = tokens.get(class_index + 1) {
            classes.insert((*class).to_string());
        }
    }
    classes
}

#[cfg(test)]
mod tests {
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
        let mut contracts = vec![contract(
            "registered",
            "RegisteredBenchmarks",
            "core.registered",
        )];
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
        contracts.push(contract(
            "unregistered",
            "UnregisteredBenchmarks",
            "core.unregistered",
        ));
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
    fn managed_cases_reject_hidden_parameter_expansion() {
        let source = r#"
            public class ParameterBenchmarks
            {
                [Params(1, 100)]
                public int Count { get; set; }

                [Benchmark(Description = "core.parameter")]
                public void Run() => BenchmarkSamples.Require("core");
            }
        "#;
        let error = benchmark_cases(source).unwrap_err();
        assert!(error.contains("one described method per case"), "{error}");
    }

    #[test]
    fn managed_sample_contract_requires_exact_retained_seed_inputs() {
        let source = benchmark_source("ManagedBenchmarks", "core.managed");
        assert_eq!(required_samples(&source).unwrap(), ["core"]);
        assert_eq!(workload_samples(&source).unwrap(), ["core"]);

        let wrong = source.replacen("WorkloadSeed(\"core\")", "WorkloadSeed(\"3d-minimal\")", 1);
        assert_ne!(
            required_samples(&wrong).unwrap(),
            workload_samples(&wrong).unwrap()
        );

        let discarded = source.replacen(
            "BenchmarkFixture fixture = BenchmarkSamples.Require(\"core\")",
            "_ = BenchmarkSamples.Require(\"core\")",
            1,
        );
        assert!(required_samples(&discarded).is_err());
    }

    fn contract(target: &str, class: &str, case: &str) -> ManagedTargetContract {
        ManagedTargetContract {
            id: target.to_string(),
            classes: BTreeSet::from([class.to_string()]),
            cases: BTreeSet::from([case.to_string()]),
            samples: vec!["core".to_string()],
        }
    }

    fn benchmark_source(class: &str, case: &str) -> String {
        format!(
            "public sealed class {class}\n{{\n    private ulong _seed;\n    public void Setup() {{ BenchmarkFixture fixture = BenchmarkSamples.Require(\"core\"); _seed = fixture.WorkloadSeed(\"core\"); }}\n    [Benchmark(Description = \"{case}\")]\n    public ulong Run() => _seed;\n}}\n"
        )
    }
}

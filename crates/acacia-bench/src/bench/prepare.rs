#[path = "prepare/cache.rs"]
pub(in crate::bench) mod cache;
#[path = "prepare/profile.rs"]
mod profile;
use super::{
    registry::{BenchmarkSelection, BenchmarkTarget},
    storage::{self, Artifact, Program, ProgramValue},
};
use acacia_bench::registry::Runner;
use serde_json::Value;
use std::{collections::BTreeMap, env, fs, path::Path, process::Command};

pub(super) fn build(
    root: &Path,
    selection: &BenchmarkSelection,
    name: &str,
    engine_profile: Option<&str>,
) -> Result<Artifact, String> {
    let home = storage::namespace::Namespace::open(&storage::home()?, root, "build")?.directory;
    let _reservation = storage::retention::reserve(&home)?;
    let artifact = build_at(root, selection, name, engine_profile, &home)?;
    storage::retention::prune(&home)?;
    if artifact
        .programs
        .iter()
        .any(|program| program.environment.contains_key("ACACIA_BENCH_PREPARATION_FAILED"))
    {
        return Err("benchmark preparation failed; successful targets remain cached".into());
    }
    Ok(artifact)
}

pub(super) fn build_at(
    root: &Path,
    selection: &BenchmarkSelection,
    name: &str,
    engine_profile: Option<&str>,
    home: &Path,
) -> Result<Artifact, String> {
    let selected_profile = profile::resolve_requested(root, engine_profile)?;
    let id = storage::identity();
    let directory = home.join("artifacts").join(&id);
    fs::create_dir_all(&directory).map_err(|error| format!("prepare {}: {error}", directory.display()))?;
    let mut artifact = Artifact {
        id,
        directory: directory.clone(),
        provenance: super::provenance::source(root)?,
        fingerprint: BTreeMap::new(),
        programs: Vec::new(),
    };
    let mut completed = Vec::new();
    let mut states = BTreeMap::new();
    for target in &selection.targets {
        let selected = BenchmarkSelection {
            targets: vec![target.clone()],
            capabilities: selection.capabilities.clone(),
            fixtures: selection.fixtures.clone(),
        };
        match build_target(
            root,
            &selected,
            &format!("target-{}", target.id),
            &selected_profile,
            home,
        ) {
            Ok(prepared) => {
                states.insert(target.id.clone(), Some(prepared.id.clone()));
                artifact.fingerprint.extend(prepared.fingerprint.clone());
                completed.push(prepared);
            }
            Err(error) => {
                eprintln!("FAILED {} preparation: {error}", target.id);
                states.insert(target.id.clone(), Some(error.clone()));
                artifact.programs.push(Program {
                    target: target.id.clone(),
                    executable: Default::default(),
                    working_directory: directory.clone(),
                    arguments: vec![],
                    environment: BTreeMap::from([("ACACIA_BENCH_PREPARATION_FAILED".into(), error.into())]),
                });
            }
        }
    }
    let path = cache::path(home, &format!("set-{name}"));
    let key = cache::key(&artifact.provenance, selection, &artifact.fingerprint, &states)?;
    if let Some(prepared) = cache::read(home, &path, &key)? {
        return Ok(prepared);
    }
    for mut prepared in completed {
        let target_directory = directory.join(&prepared.programs[0].target);
        cache::pin_at(&mut prepared, &target_directory)?;
        artifact.programs.extend(prepared.programs);
    }
    cache::store(home, &path, key, &artifact)?;
    Ok(artifact)
}

fn build_target(
    root: &Path,
    selection: &BenchmarkSelection,
    name: &str,
    selected_profile: &profile::SelectedEngineProfile,
    home: &Path,
) -> Result<Artifact, String> {
    let mut availability = BTreeMap::new();
    for target in &selection.targets {
        if let Some(reason) = profile::missing_packages(target, selected_profile)? {
            availability.insert(target.id.clone(), Some(reason));
        }
    }
    let covered = super::capabilities::available_selection(selection, &availability);
    availability.extend(super::capabilities::preflight(root, &covered)?);
    let available = super::capabilities::available_selection(selection, &availability);
    let target_profiles: BTreeMap<_, _> = available
        .targets
        .iter()
        .filter_map(|target| Some((target.id.clone(), profile::resolve_target(target, selected_profile)?)))
        .collect();
    let mut fingerprint = super::provenance::environment(root, &available)?;
    for target in &available.targets {
        if let Some(target_profile) = target_profiles.get(&target.id) {
            fingerprint.insert(
                format!("{}engine-packages", storage::target_prefix("tool", &target.id)),
                target_profile.packages.enabled().join(","),
            );
        }
    }
    let source = super::provenance::source(root)?;
    let key = cache::key(&source, selection, &fingerprint, &availability)?;
    let prepared_path = cache::path(home, name);
    if let Some(artifact) = cache::read(home, &prepared_path, &key)? {
        return Ok(artifact);
    }
    let id = storage::identity();
    let directory = home.join("artifacts").join(&id);
    fs::create_dir_all(&directory).map_err(|error| format!("prepare {}: {error}", directory.display()))?;
    let sample_root = directory.join("samples");
    for sample in available
        .targets
        .iter()
        .flat_map(|target| &target.samples)
        .collect::<std::collections::BTreeSet<_>>()
    {
        let owners = available
            .targets
            .iter()
            .filter(|target| target.samples.contains(sample))
            .map(|target| target.id.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let source = super::registry::sample_path(root, sample)?;
        copy_fixture(&source, &sample_root.join(sample), true)
            .map_err(|error| format!("targets [{owners}] sample {sample}: {error}"))?;
    }
    let mut programs = Vec::new();
    for target in &selection.targets {
        if let Some(Some(reason)) = availability.get(&target.id) {
            println!("UNAVAILABLE {}: {reason}", target.id);
            programs.push(Program {
                working_directory: directory.clone(),
                target: target.id.clone(),
                executable: Default::default(),
                arguments: vec![],
                environment: BTreeMap::from([("ACACIA_BENCH_UNAVAILABLE".into(), reason.clone().into())]),
            });
            continue;
        }
        println!("BUILD {}", target.id);
        if target.runner == Runner::Command {
            let destination = directory.join(&target.id);
            fs::create_dir_all(&destination).map_err(|error| {
                format!(
                    "{}: create program directory {}: {error}",
                    target.id,
                    destination.display()
                )
            })?;
            if let Some(source) = &target.source {
                let source_path = root.join(source);
                let filename = source_path
                    .file_name()
                    .ok_or_else(|| format!("{}: source has no filename", target.id))?;
                let source_path = super::provenance::command_source(root, &source_path)
                    .map_err(|error| format!("{}: {error}", target.id))?;
                let copy_root = if source_path.is_dir() {
                    source_path.as_path()
                } else {
                    source_path.parent().expect("repository source has a parent")
                };
                let repository = root
                    .canonicalize()
                    .map_err(|error| format!("{}: resolve repository {}: {error}", target.id, root.display()))?;
                for relative in super::provenance::inventory(root, Some(&source_path))
                    .map_err(|error| format!("{}: {error}", target.id))?
                {
                    let file = repository.join(relative);
                    if !file.is_file() {
                        continue;
                    }
                    let suffix = file
                        .strip_prefix(copy_root)
                        .map_err(|error| format!("{}: command input {}: {error}", target.id, file.display()))?;
                    let copied = if source_path.is_dir() {
                        destination.join(filename).join(suffix)
                    } else {
                        destination.join(filename)
                    };
                    copy_fixture(&file, &copied, false)
                        .map_err(|error| format!("{}: program {}: {error}", target.id, file.display()))?;
                }
            }
            let expand = |argument: &str| {
                argument
                    .replace("{root}", &root.to_string_lossy())
                    .replace("{output}", &destination.to_string_lossy())
            };
            if let Some(build) = &target.build {
                let executable = resolve_program(target, &expand(&build[0]))?;
                let status = Command::new(executable)
                    .args(build[1..].iter().map(|argument| expand(argument)))
                    .current_dir(root)
                    .status()
                    .map_err(|error| format!("{}: program {}: {error}", target.id, build[0]))?;
                if !status.success() {
                    return Err(format!(
                        "{}: program {} preparation failed: {status}",
                        target.id, build[0]
                    ));
                }
            }
            let argv = target
                .cases
                .arguments(target.command.as_deref().ok_or("command missing")?)
                .map_err(|error| format!("{}: {error}", target.id))?;
            let executable = expand(&argv[0]);
            let executable = resolve_program(target, &executable)?;
            let mut environment = sample_environment(target, &sample_root)?;
            super::fixtures::prepare(root, target, &directory, &selection.fixtures, &mut environment)?;
            programs.push(Program {
                working_directory: destination.clone(),
                target: target.id.clone(),
                executable,
                arguments: argv[1..]
                    .iter()
                    .map(|arg| ProgramValue::output_template(arg, &destination))
                    .collect(),
                environment,
            });
            continue;
        }
        if target.runner == Runner::ProjectTest {
            programs.push(prepare_project_test_target(
                root,
                target,
                &directory,
                &sample_root,
                selection,
                selected_profile,
            )?);
            continue;
        }
        if matches!(target.runner, Runner::DotnetCallgrind | Runner::DotnetExample) {
            let destination = directory.join(&target.id);
            let project = target.project.as_deref().ok_or("missing managed project")?;
            let status = Command::new("dotnet")
                .current_dir(root)
                .args(["publish", project, "--configuration", "Release", "--output"])
                .arg(&destination)
                .arg(managed_output_root_argument(root, &target.id))
                .status()
                .map_err(|e| format!("{}: program dotnet: {e}", target.id))?;
            if !status.success() {
                return Err(format!("{}: program dotnet publish failed: {status}", target.id));
            }
            let library = destination.join("libacacia_callgrind.so");
            if target.runner == Runner::DotnetCallgrind && cfg!(target_os = "linux") {
                build_managed_callgrind_shim(root, &target.id, &library)?;
            }
            let mut environment = sample_environment(target, &sample_root)?;
            if target.runner == Runner::DotnetCallgrind {
                environment.insert("ACACIA_BENCH_CALLGRIND_LIBRARY".into(), ProgramValue::path(library));
            }
            environment.insert("DOTNET_TieredCompilation".into(), "0".into());
            programs.push(Program {
                working_directory: directory.clone(),
                target: target.id.clone(),
                executable: destination.join(format!(
                    "{}{}",
                    Path::new(project)
                        .file_stem()
                        .and_then(|name| name.to_str())
                        .ok_or("managed benchmark project has no executable name")?,
                    env::consts::EXE_SUFFIX
                )),
                arguments: vec![],
                environment,
            });
            continue;
        }
        let mut environment = sample_environment(target, &sample_root)?;
        super::fixtures::prepare(root, target, &directory, &selection.fixtures, &mut environment)?;
        let mut command = Command::new("cargo");
        match target.runner {
            Runner::CargoExample => {
                command.args([
                    "build",
                    "--locked",
                    "--release",
                    "--message-format=json",
                    "-p",
                    target.package.as_deref().ok_or("missing example package")?,
                    "--example",
                    target.example.as_deref().ok_or("missing example name")?,
                ]);
            }
            Runner::CargoCriterion | Runner::CargoInstructions | Runner::CargoCallgrind | Runner::CargoCounter => {
                command.args([
                    "bench",
                    "--locked",
                    "--no-run",
                    "--message-format=json",
                    "-p",
                    target.package.as_deref().ok_or("missing package")?,
                    "--bench",
                    target.bench.as_deref().ok_or("missing bench")?,
                ]);
            }
            _ => {
                return Err(format!(
                    "{}: prepare adapter {} is not implemented",
                    target.id, target.runner
                ));
            }
        }
        command.current_dir(root).env("CARGO_INCREMENTAL", "0");
        if let Some(project) = &target.project {
            command.args(["--manifest-path", project]);
        }
        let feature_args = profile::cargo_feature_args(target, target_profiles.get(&target.id));
        if feature_args.no_default_features {
            command.arg("--no-default-features");
        }
        if !feature_args.features.is_empty() {
            command.args(["--features", &feature_args.features.join(",")]);
        }
        let output = command
            .output()
            .map_err(|e| format!("{}: program cargo: {e}", target.id))?;
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
        if !output.status.success() {
            return Err(format!("{}: program cargo build failed: {}", target.id, output.status));
        }
        let executable = String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .find_map(|message| {
                if message["reason"] != "compiler-artifact"
                    || message["target"]["name"].as_str() != target.bench.as_deref().or(target.example.as_deref())
                {
                    return None;
                }
                message["executable"].as_str().map(str::to_owned)
            })
            .ok_or_else(|| format!("{} build returned no executable", target.id))?;
        let retained = directory.join(format!("{}{}", target.id, env::consts::EXE_SUFFIX));
        fs::copy(&executable, &retained).map_err(|e| format!("{}: program {}: {e}", target.id, retained.display()))?;
        let workload_args = target
            .cases
            .arguments(&target.args)
            .map_err(|error| format!("{}: {error}", target.id))?;
        let mut arguments = vec![];
        if target.prepare {
            let fixture = directory.join(format!("{}-fixture", target.id));
            let status = Command::new(&retained)
                .args(["prepare"])
                .arg(root)
                .arg(&fixture)
                .args(&workload_args)
                .envs(
                    environment
                        .iter()
                        .map(|(key, value)| Ok((key.clone(), value.render()?)))
                        .collect::<Result<BTreeMap<_, _>, String>>()?,
                )
                .current_dir(root)
                .status()
                .map_err(|e| format!("{}: program {}: {e}", target.id, retained.display()))?;
            if !status.success() {
                return Err(format!("{} fixture preparation failed: {status}", target.id));
            }
            environment.insert("ACACIA_BENCH_FIXTURE".into(), ProgramValue::path(&fixture));
            if matches!(target.runner, Runner::CargoExample | Runner::CargoCallgrind) {
                arguments = vec!["run".into(), ProgramValue::path(fixture)];
            }
        }
        arguments.extend(workload_args.iter().cloned().map(ProgramValue::from));
        programs.push(Program {
            working_directory: directory.clone(),
            target: target.id.clone(),
            executable: retained,
            arguments,
            environment,
        });
    }
    super::provenance::record_kept_test_programs(&mut fingerprint, &available, &programs)?;
    let key = cache::key(&source, selection, &fingerprint, &availability)?;
    let artifact = Artifact {
        id,
        directory: directory.clone(),
        provenance: source,
        fingerprint,
        programs,
    };
    for program in &artifact.programs {
        if program.environment.contains_key("ACACIA_BENCH_UNAVAILABLE") {
            continue;
        }
        let metadata = fs::metadata(&program.executable).map_err(|error| {
            format!(
                "{}: inspect prepared program {}: {error}",
                program.target,
                program.executable.display()
            )
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o111 == 0 {
                return Err(format!(
                    "{}: prepared program {} is not executable",
                    program.target,
                    program.executable.display()
                ));
            }
        }
        if !metadata.is_file() {
            return Err(format!(
                "{}: prepared program {} is not a file",
                program.target,
                program.executable.display()
            ));
        }
    }
    cache::store(home, &prepared_path, key, &artifact)?;
    println!("PREPARED {} targets: {}", artifact.programs.len(), directory.display());
    Ok(artifact)
}

/// The MSBuild argument that gives a managed benchmark's publish an output
/// root of its own, so benchmarks publishing at once never share `obj`.
fn managed_output_root_argument(root: &Path, target_id: &str) -> String {
    format!(
        "-p:AcaciaDotnetOutputRoot={}",
        root.join("target/acacia-dev/managed-bench").join(target_id).display()
    )
}

/// The target's required features, plus the Callgrind shim for instruction
/// runners: acacia-benchmark-support links it only with its callgrind feature,
/// and without it every instruction measurement fails.
fn cargo_features(target: &BenchmarkTarget) -> Vec<String> {
    let mut features = target.features.clone();
    if target.runner.instructions() {
        features.push("acacia-benchmark-support/callgrind".to_owned());
    }
    features
}

fn sample_environment(target: &BenchmarkTarget, sample_root: &Path) -> Result<BTreeMap<String, ProgramValue>, String> {
    let mut samples = BTreeMap::new();
    for id in &target.samples {
        // Spelled under the artifact like the program's other paths, so
        // relocating the artifact moves it too. Resolved, it would stay in the
        // artifact it was prepared in whenever the home is spelled through a
        // symlink, as macOS's /var is for /private/var.
        let path = sample_root.join(id);
        fs::metadata(&path).map_err(|e| format!("{}: inspect sample {}: {e}", target.id, path.display()))?;
        samples.insert(id.clone(), path);
    }
    Ok(BTreeMap::from([(
        "ACACIA_BENCH_SAMPLES".into(),
        ProgramValue::Paths { paths: samples },
    )]))
}

fn copy_fixture(source: &Path, destination: &Path, exclude_builds: bool) -> Result<(), String> {
    let excluded: &[&str] = if exclude_builds { &["target", ".git"] } else { &[] };
    copy_fixture_excluding(source, destination, excluded)
}

fn copy_fixture_excluding(source: &Path, destination: &Path, excluded: &[&str]) -> Result<(), String> {
    if source.is_file() {
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("copy fixture {} to {}: {e}", source.display(), destination.display()))?;
        }
        fs::copy(source, destination)
            .map_err(|e| format!("copy fixture {} to {}: {e}", source.display(), destination.display()))?;
        return Ok(());
    }
    fs::create_dir_all(destination)
        .map_err(|e| format!("copy fixture {} to {}: {e}", source.display(), destination.display()))?;
    for entry in fs::read_dir(source)
        .map_err(|e| format!("copy fixture {} to {}: {e}", source.display(), destination.display()))?
    {
        let entry =
            entry.map_err(|e| format!("copy fixture {} to {}: {e}", source.display(), destination.display()))?;
        if entry.file_name().to_str().is_some_and(|name| excluded.contains(&name)) {
            continue;
        }
        if entry
            .file_type()
            .map_err(|e| format!("copy fixture {} to {}: {e}", source.display(), destination.display()))?
            .is_symlink()
        {
            return Err(format!("sample fixture contains a symlink: {}", entry.path().display()));
        }
        copy_fixture_excluding(&entry.path(), &destination.join(entry.file_name()), excluded)?;
    }
    Ok(())
}

fn build_managed_callgrind_shim(root: &Path, target_id: &str, destination: &Path) -> Result<(), String> {
    let output = Command::new("cargo")
        .current_dir(root)
        .env("CARGO_INCREMENTAL", "0")
        .args([
            "rustc",
            "--locked",
            "--release",
            "--message-format=json",
            "-p",
            "acacia-benchmark-support",
            "--features",
            "callgrind",
            "--lib",
            "--crate-type",
            "cdylib",
        ])
        .output()
        .map_err(|e| format!("{target_id}: program cargo: {e}"))?;
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    if !output.status.success() {
        return Err(format!(
            "{target_id}: program cargo rustc cannot build managed Callgrind shim: {}",
            output.status
        ));
    }
    let artifact = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(managed_callgrind_artifact)
        .ok_or_else(|| format!("{target_id}: cargo rustc returned no managed Callgrind shim"))?;
    fs::copy(&artifact, destination).map_err(|e| format!("{target_id}: copy {}: {e}", destination.display()))?;
    Ok(())
}

fn managed_callgrind_artifact(message: Value) -> Option<String> {
    if message["reason"] != "compiler-artifact"
        || message["target"]["name"].as_str() != Some("acacia_benchmark_support")
    {
        return None;
    }
    message["filenames"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .find(|path| path.ends_with(".so"))
        .map(str::to_owned)
}

#[cfg(all(test, unix))]
#[path = "../tests/bench/prepare/workloads.rs"]
mod tests;

fn prepare_project_test_target(
    root: &Path,
    target: &BenchmarkTarget,
    directory: &Path,
    sample_root: &Path,
    selection: &BenchmarkSelection,
    selected_profile: &profile::SelectedEngineProfile,
) -> Result<Program, String> {
    let destination = directory.join(&target.id);
    let project_copy = destination.join("project");
    let project_source = root.join(target.project.as_deref().ok_or("project-test project missing")?);
    let project_source =
        super::provenance::command_source(root, &project_source).map_err(|error| format!("{}: {error}", target.id))?;
    copy_fixture_excluding(&project_source, &project_copy, &["target", ".git", "builds", "caches"])
        .map_err(|error| format!("{}: copy project {}: {error}", target.id, project_source.display()))?;
    let executable = resolve_project_test_binary(root, target, &destination, selected_profile)?;
    let mut arguments = vec![
        ProgramValue::from("test"),
        ProgramValue::from("run"),
        ProgramValue::from("--project"),
        ProgramValue::path(&project_copy),
        ProgramValue::from("--suite"),
        ProgramValue::from("engine"),
        ProgramValue::from("--format"),
        ProgramValue::from("json"),
    ];
    if let Some(tag) = &target.test_tag {
        arguments.push(ProgramValue::from("--tag"));
        arguments.push(ProgramValue::from(tag.as_str()));
    }
    for id in &target.test_ids {
        arguments.push(ProgramValue::from("--id"));
        arguments.push(ProgramValue::from(id.as_str()));
    }
    let mut environment = sample_environment(target, sample_root)?;
    super::fixtures::prepare(root, target, directory, &selection.fixtures, &mut environment)?;
    Ok(Program {
        working_directory: destination,
        target: target.id.clone(),
        executable,
        arguments,
        environment,
    })
}

fn resolve_project_test_binary(
    root: &Path,
    target: &BenchmarkTarget,
    destination: &Path,
    selected_profile: &profile::SelectedEngineProfile,
) -> Result<std::path::PathBuf, String> {
    if let Some(override_bin) = env::var_os("ACACIA_BENCH_PROJECT_TEST_BIN") {
        let path = std::path::PathBuf::from(override_bin);
        if path.is_file() {
            let retained = destination.join(format!("acacia{}", env::consts::EXE_SUFFIX));
            fs::create_dir_all(destination)
                .map_err(|error| format!("{}: create {}: {error}", target.id, destination.display()))?;
            fs::copy(&path, &retained)
                .map_err(|error| format!("{}: copy {}: {error}", target.id, retained.display()))?;
            return Ok(retained);
        }
        return Err(format!(
            "{}: ACACIA_BENCH_PROJECT_TEST_BIN does not exist: {}",
            target.id,
            path.display()
        ));
    }
    let mut features = acacia_engine_packages::scoped_cargo_features(
        acacia_engine_packages::CargoFeatureContext::Cli,
        &selected_profile.packages,
    );
    for required in ["build", "run", "test", "import"] {
        if !features.iter().any(|feature| feature == required) {
            features.push(required.to_owned());
        }
    }
    let output = Command::new("cargo")
        .current_dir(root)
        .env("CARGO_INCREMENTAL", "0")
        .args([
            "build",
            "--locked",
            "--release",
            "--message-format=json",
            "-p",
            "acacia-cli",
            "--no-default-features",
            "--features",
            &features.join(","),
            "--bin",
            "acacia",
        ])
        .output()
        .map_err(|error| format!("{}: build acacia-cli: {error}", target.id))?;
    eprint!("{}", String::from_utf8_lossy(&output.stderr));
    if !output.status.success() {
        return Err(format!("{}: build acacia-cli failed: {}", target.id, output.status));
    }
    let executable = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|message| {
            if message["reason"] != "compiler-artifact" || message["target"]["name"].as_str() != Some("acacia") {
                return None;
            }
            message["executable"].as_str().map(str::to_owned)
        })
        .ok_or_else(|| format!("{}: acacia-cli build returned no executable", target.id))?;
    let retained = destination.join(format!("acacia{}", env::consts::EXE_SUFFIX));
    fs::create_dir_all(destination)
        .map_err(|error| format!("{}: create {}: {error}", target.id, destination.display()))?;
    fs::copy(&executable, &retained).map_err(|error| format!("{}: copy {}: {error}", target.id, retained.display()))?;
    Ok(retained)
}

pub(super) fn resolve_program(target: &BenchmarkTarget, executable: &str) -> Result<std::path::PathBuf, String> {
    if Path::new(executable).is_absolute() {
        Ok(Path::new(executable).to_path_buf())
    } else {
        acacia_fs::find_executable(executable).ok_or_else(|| format!("{}: missing program {executable}", target.id))
    }
}

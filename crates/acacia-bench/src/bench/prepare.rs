#[path = "prepare/cache.rs"]
pub(in crate::bench) mod cache;
use super::{
    registry::{BenchmarkSelection, BenchmarkTarget},
    storage::{self, Artifact, Program},
};
use acacia_bench::registry::Runner;
use serde_json::Value;
use std::{collections::BTreeMap, env, fs, path::Path, process::Command};

pub(super) fn build(
    root: &Path,
    selection: &BenchmarkSelection,
    name: &str,
) -> Result<Artifact, String> {
    let home = storage::home()?;
    let _reservation = storage::retention::reserve(&home)?;
    let artifact = build_at(root, selection, name, &home)?;
    storage::retention::prune(&home)?;
    Ok(artifact)
}

pub(super) fn build_at(
    root: &Path,
    selection: &BenchmarkSelection,
    name: &str,
    home: &Path,
) -> Result<Artifact, String> {
    let availability = super::capabilities::preflight(root, selection)?;
    let available = super::capabilities::available_selection(selection, &availability);
    let fingerprint = super::provenance::environment(root, &available)?;
    let source = super::provenance::source(root)?;
    let key = cache::key(&source, selection, &fingerprint, &availability)?;
    let prepared_path = cache::path(home, name);
    if let Some(artifact) = cache::read(home, &prepared_path, &key)? {
        return Ok(artifact);
    }
    let id = storage::identity();
    let directory = home.join("artifacts").join(&id);
    fs::create_dir_all(&directory)
        .map_err(|error| format!("prepare {}: {error}", directory.display()))?;
    let sample_root = directory.join("samples");
    for sample in available
        .targets
        .iter()
        .flat_map(|target| &target.samples)
        .collect::<std::collections::BTreeSet<_>>()
    {
        super::inspect_sample(root, sample)?;
        let source = acacia_project::scaffold::sample_project_path(sample)
            .map_err(|error| error.to_string())?;
        copy_fixture(&source, &sample_root.join(sample))?;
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
                environment: BTreeMap::from([("ACACIA_BENCH_UNAVAILABLE".into(), reason.clone())]),
            });
            continue;
        }
        println!("BUILD {}", target.id);
        if target.runner == Runner::CiBackends {
            programs.push(Program {
                working_directory: directory.clone(),
                target: target.id.clone(),
                executable: super::ci::prepare(root, &directory.join(&target.id))
                    .map_err(|error| format!("{}: program just: {error}", target.id))?,
                arguments: vec![],
                environment: BTreeMap::new(),
            });
            continue;
        }
        if target.runner == Runner::Command {
            let destination = directory.join(&target.id);
            fs::create_dir_all(&destination).map_err(|error| error.to_string())?;
            if let Some(source) = &target.source {
                let source_path = root.join(source);
                let filename = source_path
                    .file_name()
                    .ok_or_else(|| format!("{}: source has no filename", target.id))?;
                fs::copy(&source_path, destination.join(filename)).map_err(|error| {
                    format!("{}: program {}: {error}", target.id, source_path.display())
                })?;
            }
            let expand = |argument: &str| {
                argument
                    .replace("{root}", &root.to_string_lossy())
                    .replace("{output}", &destination.to_string_lossy())
            };
            if let Some(build) = &target.build {
                let status = Command::new(expand(&build[0]))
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
            let argv = target.command.as_ref().ok_or("command missing")?;
            let executable = expand(&argv[0]);
            let executable = if Path::new(&executable).is_absolute() {
                Path::new(&executable).to_path_buf()
            } else {
                env::split_paths(&env::var_os("PATH").unwrap_or_default())
                    .map(|path| path.join(&executable))
                    .find(|path| path.is_file())
                    .ok_or_else(|| format!("{}: missing program {executable}", target.id))?
            };
            programs.push(Program {
                working_directory: destination.clone(),
                target: target.id.clone(),
                executable,
                arguments: argv[1..].iter().map(|arg| expand(arg)).collect(),
                environment: BTreeMap::new(),
            });
            continue;
        }
        if target.runner == Runner::BundleSize {
            let prepared = super::bundle_size::prepare(root, target, &directory.join(&target.id))
                .map_err(|error| format!("{}: program cargo: {error}", target.id))?;
            programs.push(Program {
                working_directory: directory.clone(),
                target: target.id.clone(),
                executable: prepared,
                arguments: vec![],
                environment: BTreeMap::new(),
            });
            continue;
        }
        if matches!(
            target.runner,
            Runner::DotnetCallgrind | Runner::DotnetExample
        ) {
            let destination = directory.join(&target.id);
            let project = target.project.as_deref().ok_or("missing managed project")?;
            let status = Command::new("dotnet")
                .current_dir(root)
                .args(["publish", project, "--configuration", "Release", "--output"])
                .arg(&destination)
                .args([
                    "-p:AcaciaSkipNativeBuild=true",
                    "-p:SkipCargoBuildForTests=true",
                ])
                .status()
                .map_err(|e| format!("{}: program dotnet: {e}", target.id))?;
            if !status.success() {
                return Err(format!(
                    "{}: program dotnet publish failed: {status}",
                    target.id
                ));
            }
            let library = destination.join("libacacia_callgrind.so");
            if target.runner == Runner::DotnetCallgrind && cfg!(target_os = "linux") {
                let status = Command::new("cc")
                    .current_dir(root)
                    .args([
                        "-shared",
                        "-fPIC",
                        "-O2",
                        "crates/acacia-benchmark-support/src/callgrind.c",
                        "-o",
                    ])
                    .arg(&library)
                    .status()
                    .map_err(|e| format!("{}: program cc: {e}", target.id))?;
                if !status.success() {
                    return Err(format!(
                        "{}: program cc cannot build managed Callgrind shim",
                        target.id
                    ));
                }
            }
            let mut environment = sample_environment(target, &sample_root)?;
            if target.runner == Runner::DotnetCallgrind {
                environment.insert(
                    "ACACIA_BENCH_CALLGRIND_LIBRARY".into(),
                    library.to_string_lossy().into_owned(),
                );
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
        environment.insert("ACACIA_BENCH_TARGET".into(), target.id.clone());
        super::fixtures::prepare(
            root,
            target,
            &directory,
            &selection.fixtures,
            &mut environment,
        )?;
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
            Runner::CargoCriterion
            | Runner::CargoInstructions
            | Runner::CargoCallgrind
            | Runner::CargoCounter => {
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
        if !target.features.is_empty() {
            command.args(["--features", &target.features.join(",")]);
        }
        let output = command
            .output()
            .map_err(|e| format!("{}: program cargo: {e}", target.id))?;
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
        if !output.status.success() {
            return Err(format!(
                "{}: program cargo build failed: {}",
                target.id, output.status
            ));
        }
        let executable = String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .find_map(|message| {
                if message["reason"] != "compiler-artifact"
                    || message["target"]["name"].as_str()
                        != target.bench.as_deref().or(target.example.as_deref())
                {
                    return None;
                }
                message["executable"].as_str().map(str::to_owned)
            })
            .ok_or_else(|| format!("{} build returned no executable", target.id))?;
        let retained = directory.join(format!("{}{}", target.id, env::consts::EXE_SUFFIX));
        fs::copy(&executable, &retained)
            .map_err(|e| format!("{}: program {}: {e}", target.id, retained.display()))?;
        let mut arguments = vec![];
        if target.prepare {
            let fixture = directory.join(format!("{}-fixture", target.id));
            let status = Command::new(&retained)
                .args(["prepare"])
                .arg(root)
                .arg(&fixture)
                .envs(&environment)
                .current_dir(root)
                .status()
                .map_err(|e| format!("{}: program {}: {e}", target.id, retained.display()))?;
            if !status.success() {
                return Err(format!(
                    "{} fixture preparation failed: {status}",
                    target.id
                ));
            }
            environment.insert(
                "ACACIA_BENCH_FIXTURE".into(),
                fixture.to_string_lossy().into_owned(),
            );
            if target.runner == Runner::CargoExample {
                arguments = vec!["run".into(), fixture.to_string_lossy().into_owned()];
            }
        }
        programs.push(Program {
            working_directory: directory.clone(),
            target: target.id.clone(),
            executable: retained,
            arguments,
            environment,
        });
    }
    let artifact = Artifact {
        id,
        provenance: source,
        fingerprint,
        programs,
    };
    cache::store(home, &prepared_path, key, &artifact)?;
    println!(
        "PREPARED {} targets: {}",
        artifact.programs.len(),
        directory.display()
    );
    Ok(artifact)
}

fn sample_environment(
    target: &BenchmarkTarget,
    sample_root: &Path,
) -> Result<BTreeMap<String, String>, String> {
    let mut samples = BTreeMap::new();
    for id in &target.samples {
        let path = sample_root.join(id);
        let path = fs::canonicalize(path).map_err(|e| e.to_string())?;
        samples.insert(id, path.to_string_lossy().into_owned());
    }
    Ok(BTreeMap::from([(
        "ACACIA_BENCH_SAMPLES".into(),
        serde_json::to_string(&samples).map_err(|e| e.to_string())?,
    )]))
}

fn copy_fixture(source: &Path, destination: &Path) -> Result<(), String> {
    if source.is_file() {
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::copy(source, destination).map_err(|e| e.to_string())?;
        return Ok(());
    }
    fs::create_dir_all(destination).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(source).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_name() == "target" || entry.file_name() == ".git" {
            continue;
        }
        if entry.file_type().map_err(|e| e.to_string())?.is_symlink() {
            return Err("sample fixture contains a symlink".into());
        }
        copy_fixture(&entry.path(), &destination.join(entry.file_name()))?;
    }
    Ok(())
}

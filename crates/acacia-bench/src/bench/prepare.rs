use super::schema::Runner;
use super::{
    registry::{BenchmarkSelection, BenchmarkTarget},
    storage::{self, Artifact, Program},
};
use serde_json::Value;
use std::{collections::BTreeMap, env, fs, path::Path, process::Command};

pub(super) fn build(
    root: &Path,
    selection: &BenchmarkSelection,
    name: &str,
) -> Result<Artifact, String> {
    build_at(root, selection, name, &storage::home()?)
}

pub(super) fn build_at(
    root: &Path,
    selection: &BenchmarkSelection,
    name: &str,
    home: &Path,
) -> Result<Artifact, String> {
    let id = storage::identity();
    let directory = home.join("artifacts").join(&id);
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let sample_root = directory.join("samples");
    for sample in &selection.samples {
        super::inspect_sample(root, sample)?;
        let source =
            acacia_project::scaffold::sample_project_path(sample).map_err(|e| e.to_string())?;
        copy_fixture(&source, &sample_root.join(sample))?;
    }
    let availability = super::capabilities::preflight(root, selection)?;
    let mut programs = Vec::new();
    for target in &selection.targets {
        if let Some(capability) = (target.instructions() && !cfg!(target_os = "linux"))
            .then(|| "linux".to_owned())
            .or_else(|| {
                (target.capabilities.iter().any(|c| c == "ci-workers")
                    && env::var_os("ACACIA_BENCH_CI_SOURCE").is_none())
                .then(|| "ci-workers".to_owned())
            })
        {
            programs.push(Program {
                target: target.id.clone(),
                executable: Default::default(),
                arguments: vec![],
                environment: BTreeMap::from([("ACACIA_BENCH_UNAVAILABLE".into(), capability)]),
            });
            continue;
        }
        if let Some(capability) = target
            .capabilities
            .iter()
            .find(|capability| availability.get(*capability) == Some(&false))
        {
            programs.push(Program {
                target: target.id.clone(),
                executable: Default::default(),
                arguments: vec![],
                environment: BTreeMap::from([(
                    "ACACIA_BENCH_UNAVAILABLE".into(),
                    capability.clone(),
                )]),
            });
            println!("UNAVAILABLE {}: {capability}", target.id);
            continue;
        }
        println!("BUILD {}", target.id);
        if target
            .capabilities
            .iter()
            .any(|capability| capability == "macos")
            && !cfg!(target_os = "macos")
        {
            programs.push(Program {
                target: target.id.clone(),
                executable: std::path::PathBuf::new(),
                arguments: vec![],
                environment: BTreeMap::from([("ACACIA_BENCH_UNAVAILABLE".into(), "macos".into())]),
            });
            println!("UNAVAILABLE {}: macos", target.id);
            continue;
        }
        if target.runner == Runner::CiBackends {
            let marker = super::ci::prepare(root, &directory.join(&target.id))?;
            programs.push(Program {
                target: target.id.clone(),
                executable: marker,
                arguments: vec![],
                environment: BTreeMap::new(),
            });
            continue;
        }
        let unavailable = if target
            .capabilities
            .iter()
            .any(|capability| capability == "unix")
            && !cfg!(unix)
        {
            Some("unix")
        } else if target
            .capabilities
            .iter()
            .any(|capability| capability == "linux")
            && !cfg!(target_os = "linux")
        {
            Some("linux")
        } else if target
            .capabilities
            .iter()
            .any(|capability| capability == "windows")
            && !cfg!(target_os = "windows")
        {
            Some("windows")
        } else if target
            .capabilities
            .iter()
            .any(|capability| capability == "ios-simulator")
            && (!cfg!(target_os = "macos") || env::var_os("ACACIA_BENCH_IOS_SIMULATOR").is_none())
        {
            Some("ios-simulator")
        } else if target
            .capabilities
            .iter()
            .any(|capability| capability == "android-emulator")
            && env::var_os("ACACIA_BENCH_ANDROID_SERIAL").is_none()
        {
            Some("android-emulator")
        } else if target
            .capabilities
            .iter()
            .any(|capability| capability == "linux-network-isolation")
            && !cfg!(all(target_os = "linux", target_arch = "x86_64"))
        {
            Some("linux-network-isolation")
        } else {
            None
        };
        if let Some(capability) = unavailable {
            println!("UNAVAILABLE {}: {capability}", target.id);
            programs.push(Program {
                target: target.id.clone(),
                executable: std::path::PathBuf::new(),
                arguments: vec![],
                environment: BTreeMap::from([(
                    "ACACIA_BENCH_UNAVAILABLE".into(),
                    capability.into(),
                )]),
            });
            continue;
        }
        if target.runner == Runner::Command {
            let destination = directory.join(&target.id);
            fs::create_dir_all(&destination).map_err(|error| error.to_string())?;
            let expand = |argument: &str| {
                argument
                    .replace("{root}", &root.to_string_lossy())
                    .replace("{output}", &destination.to_string_lossy())
            };
            let build = target.build.as_ref().ok_or("command build missing")?;
            let status = Command::new(expand(&build[0]))
                .args(build[1..].iter().map(|arg| expand(arg)))
                .current_dir(root)
                .status()
                .map_err(|error| error.to_string())?;
            if !status.success() {
                return Err(format!("{} preparation failed: {status}", target.id));
            }
            let argv = target.command.as_ref().ok_or("command missing")?;
            let executable = expand(&argv[0]);
            let executable = if Path::new(&executable).is_absolute() {
                Path::new(&executable).to_path_buf()
            } else {
                env::split_paths(&env::var_os("PATH").unwrap_or_default())
                    .map(|path| path.join(&executable))
                    .find(|path| path.is_file())
                    .ok_or_else(|| format!("missing command executable {executable}"))?
            };
            programs.push(Program {
                target: target.id.clone(),
                executable,
                arguments: argv[1..].iter().map(|arg| expand(arg)).collect(),
                environment: BTreeMap::new(),
            });
            continue;
        }
        if target.runner == Runner::BundleSize {
            let prepared = super::bundle_size::prepare(root, target, &directory.join(&target.id))?;
            programs.push(Program {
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
                .map_err(|e| e.to_string())?;
            if !status.success() {
                return Err(format!("managed preparation failed: {status}"));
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
                    .map_err(|e| e.to_string())?;
                if !status.success() {
                    return Err("cannot build managed Callgrind shim".into());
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
        super::fixtures::prepare(root, target, &directory, &mut environment)?;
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
            .map_err(|e| format!("build {}: {e}", target.id))?;
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
        if !output.status.success() {
            return Err(format!("{} build failed: {}", target.id, output.status));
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
        fs::copy(executable, &retained).map_err(|e| e.to_string())?;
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
                .map_err(|e| e.to_string())?;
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
            target: target.id.clone(),
            executable: retained,
            arguments,
            environment,
        });
    }
    let artifact = Artifact {
        id,
        provenance: super::provenance::source(root)?,
        fingerprint: super::provenance::environment(root, selection)?,
        programs,
    };
    storage::write(
        &home.join("prepared").join(format!(
            "{}-{name}.json",
            super::provenance::workspace_key(root)
        )),
        &artifact,
    )?;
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

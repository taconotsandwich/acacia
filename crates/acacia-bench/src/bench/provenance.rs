use super::{
    registry::BenchmarkSelection,
    storage::{Program, target_prefix},
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) fn inventory(root: &Path, source: Option<&Path>) -> Result<Vec<PathBuf>, String> {
    let mut command = Command::new("git");
    command
        .current_dir(root)
        .args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"]);
    if let Some(source) = source {
        let source = command_source(root, source)?;
        let repository = root
            .canonicalize()
            .map_err(|error| format!("resolve repository {}: {error}", root.display()))?;
        let relative = source.strip_prefix(&repository).map_err(|error| {
            format!(
                "source {} under repository {}: {error}",
                source.display(),
                repository.display()
            )
        })?;
        command.arg("--").arg(relative);
    }
    let output = command
        .output()
        .map_err(|error| format!("inventory source in {}: program git ls-files: {error}", root.display()))?;
    if !output.status.success() {
        return Err(format!(
            "inventory source in {}: program git ls-files failed with {}: {}",
            root.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let mut paths = output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .collect::<Vec<_>>();
    paths.sort_unstable();
    paths.dedup();
    paths
        .into_iter()
        .map(|path| {
            std::str::from_utf8(path).map(PathBuf::from).map_err(|error| {
                format!(
                    "decode source path {} in {}: {error}",
                    String::from_utf8_lossy(path),
                    root.display()
                )
            })
        })
        .collect()
}

pub(super) fn command_source(root: &Path, source: &Path) -> Result<PathBuf, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("resolve repository {}: {error}", root.display()))?;
    let path = source
        .canonicalize()
        .map_err(|error| format!("resolve command source {}: {error}", source.display()))?;
    if !path.starts_with(&root) {
        return Err(format!(
            "command source {} is outside repository {}",
            path.display(),
            root.display()
        ));
    }
    Ok(path)
}

pub(super) fn source(root: &Path) -> Result<String, String> {
    let mut digest = Sha256::new();
    digest.update(root.as_os_str().as_encoded_bytes());
    for path in inventory(root, None)? {
        let path = path.as_os_str().as_encoded_bytes();
        let name = std::str::from_utf8(path).map_err(|error| {
            format!(
                "decode source path {} in {}: {error}",
                String::from_utf8_lossy(path),
                root.display()
            )
        })?;
        let file = root.join(name);
        if file.is_file() {
            digest.update((path.len() as u64).to_le_bytes());
            digest.update(path);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                digest.update(
                    fs::metadata(&file)
                        .map_err(|error| format!("read source permissions {}: {error}", file.display()))?
                        .permissions()
                        .mode()
                        .to_le_bytes(),
                );
            }
            let bytes = fs::read(&file).map_err(|error| format!("read source input {}: {error}", file.display()))?;
            digest.update((bytes.len() as u64).to_le_bytes());
            digest.update(bytes);
        }
    }
    Ok(hex(&digest.finalize()))
}

pub(super) fn environment(root: &Path, selection: &BenchmarkSelection) -> Result<BTreeMap<String, String>, String> {
    let targets = selection
        .targets
        .iter()
        .map(|target| target.id.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let mut fields = BTreeMap::from([
        ("os".into(), std::env::consts::OS.into()),
        ("arch".into(), std::env::consts::ARCH.into()),
    ]);
    for file in [
        ".config/dev-tools.toml",
        "global.json",
        "rust-toolchain.toml",
        ".cargo/config.toml",
    ] {
        let path = root.join(file);
        if path.is_file() {
            fields.insert(
                format!("configuration.{file}"),
                hex(&Sha256::digest(fs::read(&path).map_err(|error| {
                    format!(
                        "benchmark targets [{targets}]: read environment configuration {}: {error}",
                        path.display()
                    )
                })?)),
            );
        }
    }
    for target in &selection.targets {
        if matches!(
            target.runner,
            acacia_bench::registry::Runner::CargoCriterion
                | acacia_bench::registry::Runner::CargoInstructions
                | acacia_bench::registry::Runner::CargoCallgrind
                | acacia_bench::registry::Runner::CargoCounter
                | acacia_bench::registry::Runner::CargoExample
                | acacia_bench::registry::Runner::ProjectTest
        ) {
            fields.insert(
                format!("{}rustc", target_prefix("tool", &target.id)),
                version(root, "rustc", &["-vV"]).map_err(|error| format!("{}: {error}", target.id))?,
            );
        }
        if target.runner == acacia_bench::registry::Runner::ProjectTest
            && let Some(override_bin) = std::env::var_os("ACACIA_BENCH_PROJECT_TEST_BIN")
        {
            fields.insert(
                test_program_field(&target.id),
                test_program_sha256(&target.id, Path::new(&override_bin))?,
            );
        }
        for (program, arguments) in &target.tools {
            fields.insert(
                format!("{}{program}", target_prefix("tool", &target.id)),
                version(root, program, &arguments.iter().map(String::as_str).collect::<Vec<_>>())
                    .map_err(|error| format!("{}: program {program}: {error}", target.id))?,
            );
        }
    }
    for target in &selection.targets {
        for capability in &target.capabilities {
            if let Some(variable) = &selection.capabilities[capability].environment {
                fields.insert(
                    format!(
                        "{}{capability}.environment.{variable}",
                        target_prefix("capability", &target.id)
                    ),
                    std::env::var(variable).map_err(|error| {
                        format!("{}: capability {capability} environment {variable}: {error}", target.id)
                    })?,
                );
            }
            for (program, arguments) in &selection.capabilities[capability].tools {
                fields.insert(
                    format!("{}{program}", target_prefix("tool", &target.id)),
                    version(root, program, &arguments.iter().map(String::as_str).collect::<Vec<_>>())
                        .map_err(|error| format!("{}: program {program}: {error}", target.id))?,
                );
            }
        }
    }
    if let Ok(cpu) = fs::read_to_string("/proc/cpuinfo") {
        let identity = cpu
            .split("\n\n")
            .next()
            .unwrap_or(&cpu)
            .lines()
            .filter(|line| {
                ["vendor_id", "model name", "cpu family", "model", "stepping", "flags"]
                    .iter()
                    .any(|field| line.split_once(':').is_some_and(|(name, _)| name.trim() == *field))
            })
            .collect::<Vec<_>>()
            .join("\n");
        fields.insert("cpu".into(), identity);
    }
    // How many programs a build or a check starts at once stays out: it changes
    // neither a built program nor what one counts, and a timed comparison runs
    // its reference beside the candidate at the same setting.
    for variable in [
        "CARGO_ENCODED_RUSTFLAGS",
        "CARGO_PROFILE_RELEASE_LTO",
        "CARGO_PROFILE_RELEASE_CODEGEN_UNITS",
        "CARGO_PROFILE_BENCH_LTO",
        "CARGO_PROFILE_BENCH_CODEGEN_UNITS",
        "CARGO_BUILD_TARGET",
        "RUSTFLAGS",
        "ACACIA_GPU_TEST_ADAPTER",
    ] {
        fields.insert(variable.into(), std::env::var(variable).unwrap_or_default());
    }
    for file in ["cpu.max", "memory.max"] {
        if let Ok(value) = fs::read_to_string(Path::new("/sys/fs/cgroup").join(file)) {
            fields.insert(file.into(), value);
        }
    }
    Ok(fields)
}

/// Names in `fields` the test programs `programs` kept a copy of, in place of
/// what `ACACIA_BENCH_PROJECT_TEST_BIN` named when `fields` was made: that
/// file can change before it is copied, and the copy is what runs.
pub(super) fn record_kept_test_programs(
    fields: &mut BTreeMap<String, String>,
    selection: &BenchmarkSelection,
    programs: &[Program],
) -> Result<(), String> {
    for target in &selection.targets {
        if let Some(recorded) = fields.get_mut(&test_program_field(&target.id))
            && let Some(program) = programs.iter().find(|program| program.target == target.id)
        {
            *recorded = test_program_sha256(&target.id, &program.executable)?;
        }
    }
    Ok(())
}

fn test_program_field(target: &str) -> String {
    format!("{}project-test-bin", target_prefix("tool", target))
}

fn test_program_sha256(target: &str, path: &Path) -> Result<String, String> {
    fs::read(path)
        .map(|bytes| hex(&Sha256::digest(bytes)))
        .map_err(|error| format!("{target}: read project test program {}: {error}", path.display()))
}

fn version(root: &Path, program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .current_dir(root)
        .args(args)
        .output()
        .map_err(|error| {
            format!(
                "identify benchmark tool: program {program} {args:?} in {}: {error}",
                root.display()
            )
        })?;
    if !output.status.success() {
        return Err(format!(
            "identify benchmark tool: program {program} {args:?} in {} failed with {}: {}",
            root.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

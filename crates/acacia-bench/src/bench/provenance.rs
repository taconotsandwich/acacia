use super::registry::BenchmarkSelection;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path, process::Command};

pub(super) fn source(root: &Path) -> Result<String, String> {
    let output = Command::new("git")
        .current_dir(root)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output()
        .map_err(|error| {
            format!(
                "inventory source in {}: program git ls-files: {error}",
                root.display()
            )
        })?;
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
    let mut digest = Sha256::new();
    let revision = Command::new("git")
        .current_dir(root)
        .args(["rev-parse", "--verify", "HEAD"])
        .output()
        .map_err(|error| {
            format!(
                "source revision in {}: program git rev-parse: {error}",
                root.display()
            )
        })?;
    if revision.status.success() {
        digest.update(&revision.stdout);
    }
    digest.update(root.as_os_str().as_encoded_bytes());
    for path in paths {
        let name = std::str::from_utf8(path).map_err(|error| {
            format!(
                "decode source path {} in {}: {error}",
                String::from_utf8_lossy(path),
                root.display()
            )
        })?;
        if name.ends_with(".md") || name.ends_with("/Cargo.lock") {
            continue;
        }
        let file = root.join(name);
        if file.is_file() {
            digest.update((path.len() as u64).to_le_bytes());
            digest.update(path);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                digest.update(
                    fs::metadata(&file)
                        .map_err(|error| {
                            format!("read source permissions {}: {error}", file.display())
                        })?
                        .permissions()
                        .mode()
                        .to_le_bytes(),
                );
            }
            let bytes = fs::read(&file)
                .map_err(|error| format!("read source input {}: {error}", file.display()))?;
            digest.update((bytes.len() as u64).to_le_bytes());
            digest.update(bytes);
        }
    }
    Ok(hex(&digest.finalize()))
}

pub(super) fn environment(
    root: &Path,
    selection: &BenchmarkSelection,
) -> Result<BTreeMap<String, String>, String> {
    let targets = selection
        .targets
        .iter()
        .map(|target| target.id.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let mut fields = BTreeMap::from([
        ("os".into(), std::env::consts::OS.into()),
        ("arch".into(), std::env::consts::ARCH.into()),
        (
            "rustc".into(),
            version(root, "rustc", &["-vV"])
                .map_err(|error| format!("benchmark targets [{targets}]: {error}"))?,
        ),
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
        for (program, arguments) in &target.tools {
            fields.insert(
                format!("tool.{}.{program}", target.id),
                version(
                    root,
                    program,
                    &arguments.iter().map(String::as_str).collect::<Vec<_>>(),
                )
                .map_err(|error| format!("{}: program {program}: {error}", target.id))?,
            );
        }
    }
    for target in &selection.targets {
        for capability in &target.capabilities {
            if let Some(variable) = &selection.capabilities[capability].environment {
                fields.insert(
                    format!(
                        "capability.{}.{capability}.environment.{variable}",
                        target.id
                    ),
                    std::env::var(variable).map_err(|error| {
                        format!(
                            "{}: capability {capability} environment {variable}: {error}",
                            target.id
                        )
                    })?,
                );
            }
            for (program, arguments) in &selection.capabilities[capability].tools {
                fields.insert(
                    format!("tool.{}.{program}", target.id),
                    version(
                        root,
                        program,
                        &arguments.iter().map(String::as_str).collect::<Vec<_>>(),
                    )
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
                [
                    "vendor_id",
                    "model name",
                    "cpu family",
                    "model",
                    "stepping",
                    "flags",
                ]
                .iter()
                .any(|field| {
                    line.split_once(':')
                        .is_some_and(|(name, _)| name.trim() == *field)
                })
            })
            .collect::<Vec<_>>()
            .join("\n");
        fields.insert("cpu".into(), identity);
    }
    for variable in [
        "CARGO_BUILD_JOBS",
        "CARGO_ENCODED_RUSTFLAGS",
        "CARGO_PROFILE_RELEASE_LTO",
        "CARGO_PROFILE_RELEASE_CODEGEN_UNITS",
        "CARGO_PROFILE_BENCH_LTO",
        "CARGO_PROFILE_BENCH_CODEGEN_UNITS",
        "CARGO_BUILD_TARGET",
        "RUSTFLAGS",
        "RUST_TEST_THREADS",
        "ACACIA_CHECK_RATIO",
        "NEXTEST_TEST_THREADS",
        "ACACIA_CHECK_JOBS",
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

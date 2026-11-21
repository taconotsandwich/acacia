use super::registry::BenchmarkSelection;
use super::schema::Runner;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path, process::Command};

pub(super) fn workspace_key(root: &Path) -> String {
    hex(&Sha256::digest(root.as_os_str().as_encoded_bytes()))
}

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
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("cannot inventory prepared source inputs".into());
    }
    let mut paths = output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .collect::<Vec<_>>();
    paths.sort_unstable();
    paths.dedup();
    let mut digest = Sha256::new();
    digest.update(root.as_os_str().as_encoded_bytes());
    for path in paths {
        let name = std::str::from_utf8(path).map_err(|e| e.to_string())?;
        if name.ends_with(".md") || name.ends_with("/Cargo.lock") {
            continue;
        }
        let file = root.join(name);
        if file.is_file() {
            digest.update((path.len() as u64).to_le_bytes());
            digest.update(path);
            let bytes = fs::read(file).map_err(|e| e.to_string())?;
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
    let mut fields = BTreeMap::from([
        ("os".into(), std::env::consts::OS.into()),
        ("arch".into(), std::env::consts::ARCH.into()),
        ("rustc".into(), version(root, "rustc", &["-vV"])?),
    ]);
    if selection.targets.iter().any(|target| {
        matches!(
            target.runner,
            Runner::DotnetCallgrind | Runner::DotnetExample
        )
    }) {
        fields.insert(
            "dotnet-sdk".into(),
            version(root, "dotnet", &["--version"])?,
        );
        fields.insert(
            "dotnet".into(),
            version(root, "dotnet", &["--list-runtimes"])?,
        );
    }
    if cfg!(target_os = "linux")
        && selection.targets.iter().any(|target| {
            target.instructions()
                || target.runner == Runner::CargoCallgrind
                || target.runner == Runner::DotnetCallgrind
                || target.runner == Runner::CargoCriterion && target.capabilities.is_empty()
        })
    {
        fields.insert(
            "valgrind".into(),
            version(root, "valgrind", &["--version"])?,
        );
    }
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
                hex(&Sha256::digest(
                    fs::read(path).map_err(|error| error.to_string())?,
                )),
            );
        }
    }
    for target in &selection.targets {
        for (program, arguments) in &target.tools {
            fields.insert(
                format!("tool.{program}"),
                version(
                    root,
                    program,
                    &arguments.iter().map(String::as_str).collect::<Vec<_>>(),
                )?,
            );
        }
    }
    if selection.targets.iter().any(|target| {
        target.capabilities.iter().any(|capability| {
            matches!(
                capability.as_str(),
                "chrome-for-testing" | "android-emulator" | "ios-simulator"
            )
        })
    }) {
        fields.insert("node".into(), version(root, "node", &["--version"])?);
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
        .map_err(|e| format!("{program}: {e}"))?;
    if !output.status.success() {
        return Err(format!("cannot identify {program}"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

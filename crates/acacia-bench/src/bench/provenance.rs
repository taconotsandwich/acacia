use super::registry::BenchmarkSelection;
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
        if name.ends_with(".md") {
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
            target.runner.as_str(),
            "dotnet-callgrind" | "dotnet-example"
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
            target.runner.contains("instructions")
                || target.runner == "cargo-callgrind"
                || target.runner == "dotnet-callgrind"
                || target.runner == "cargo-criterion" && target.capabilities.is_empty()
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
    if selection.targets.iter().any(|target| {
        target.prepare
            && matches!(
                target.package.as_deref(),
                Some("acacia-video" | "acacia-audio-event")
            )
    }) {
        fields.insert("ffmpeg".into(), version(root, "ffmpeg", &["-version"])?);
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
    for target in &selection.targets {
        if target.runner == "cargo-test" || target.prepare || target.example.is_some() {
            let package = if let Some(project) = &target.project {
                root.join(project)
                    .parent()
                    .ok_or("invalid project path")?
                    .to_path_buf()
            } else {
                root.join("crates")
                    .join(target.package.as_deref().ok_or("fixture package missing")?)
            };
            let mut digest = Sha256::new();
            for folder in [
                package.join("src/tests"),
                package.join("tests"),
                package.join("examples"),
            ] {
                super::test_harness::visit(&folder, &mut |path| {
                    digest.update(
                        path.strip_prefix(&package)
                            .map_err(|error| error.to_string())?
                            .as_os_str()
                            .as_encoded_bytes(),
                    );
                    digest.update(fs::read(path).map_err(|error| error.to_string())?);
                    Ok(())
                })?;
            }
            fields.insert(
                format!("test-fixtures.{}", target.id),
                hex(&digest.finalize()),
            );
        }
        fields.insert(format!("target.{}", target.id), format!("{target:?}"));
    }
    for sample in &selection.samples {
        let path =
            acacia_project::scaffold::sample_project_path(sample).map_err(|e| e.to_string())?;
        let mut digest = Sha256::new();
        hash_tree(&path, &mut digest)?;
        fields.insert(format!("fixture.{sample}"), hex(&digest.finalize()));
    }
    Ok(fields)
}

fn hash_tree(path: &Path, digest: &mut Sha256) -> Result<(), String> {
    if path.is_file() {
        digest.update(fs::read(path).map_err(|e| e.to_string())?);
        return Ok(());
    }
    let mut entries = fs::read_dir(path)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        if entry.file_name().to_string_lossy().starts_with('.') || entry.file_name() == "target" {
            continue;
        }
        if entry.file_type().map_err(|e| e.to_string())?.is_symlink() {
            return Err("fixture symlinks are not supported".into());
        }
        digest.update(entry.file_name().as_encoded_bytes());
        hash_tree(&entry.path(), digest)?;
    }
    Ok(())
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

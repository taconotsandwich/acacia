use super::{
    registry::BenchmarkTarget,
    storage::{self, Program},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Deserialize, Serialize)]
struct Prepared {
    kind: String,
    root: PathBuf,
    files: BTreeMap<PathBuf, String>,
    python: PathBuf,
    python_sha256: String,
    python_version: String,
}

fn variable(kind: &str) -> Option<&'static str> {
    match kind {
        "pulseaudio" => Some("ACACIA_AUDIO_PULSE_SYSROOT"),
        "pipewire" => Some("ACACIA_AUDIO_PIPEWIRE_BIN"),
        _ => None,
    }
}

pub(super) fn unavailable(target: &BenchmarkTarget) -> Option<String> {
    target
        .fixtures
        .iter()
        .find(|kind| variable(kind).is_some_and(|key| std::env::var_os(key).is_none()))
        .map(|kind| format!("{kind}-fixture"))
}

pub(super) fn prepare(
    root: &Path,
    kind: &str,
    directory: &Path,
    environment: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    let variable = variable(kind).ok_or("unknown native audio fixture")?;
    let source =
        PathBuf::from(std::env::var_os(variable).ok_or_else(|| format!("{variable} is required"))?);
    if !source.is_absolute() || !source.is_dir() {
        return Err(format!(
            "{variable} must name an absolute prepared tool directory"
        ));
    }
    let destination = directory.join(format!("native-{kind}"));
    let marker = destination.join("prepared.json");
    if !marker.exists() {
        fs::create_dir_all(&destination).map_err(|error| error.to_string())?;
        copy_tree(&source, &destination.join("tools"))?;
        let fixtures = root.join("crates/acacia-audio/tests/fixtures");
        let scripts = destination.join("fixture");
        fs::create_dir_all(&scripts).map_err(|error| error.to_string())?;
        for entry in fs::read_dir(&fixtures).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            if entry.path().extension().is_some_and(|value| value == "py") {
                fs::copy(entry.path(), scripts.join(entry.file_name()))
                    .map_err(|error| error.to_string())?;
            }
        }
        copy_tree(&fixtures.join(kind), &scripts.join(kind))?;
        let python_output = Command::new("python3")
            .args([
                "-c",
                "import sys; print(sys.executable); print(sys.version)",
            ])
            .output()
            .map_err(|error| error.to_string())?;
        if !python_output.status.success() {
            return Err("cannot identify Python fixture runtime".into());
        }
        let text = String::from_utf8(python_output.stdout).map_err(|error| error.to_string())?;
        let (python, python_version) = text
            .split_once('\n')
            .ok_or("missing Python runtime identity")?;
        let python = Path::new(python)
            .canonicalize()
            .map_err(|error| error.to_string())?;
        if python.components().any(|part| part.as_os_str() == "target") {
            return Err("Python fixture runtime must remain outside target folders".into());
        }
        let python_sha256 = hash(&fs::read(&python).map_err(|error| error.to_string())?);
        if kind == "pulseaudio" && !destination.join("tools/bin/pactl").is_file() {
            let pactl = std::env::var_os("PATH")
                .into_iter()
                .flat_map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
                .map(|path| path.join("pactl"))
                .find(|path| path.is_file())
                .ok_or("pactl is required during fixture preparation")?;
            fs::copy(pactl, destination.join("tools/bin/pactl"))
                .map_err(|error| error.to_string())?;
        }
        let required = if kind == "pulseaudio" {
            vec!["bin/pulseaudio", "bin/pactl"]
        } else {
            vec!["pipewire", "pw-dump", "pw-cli", "pw-link", "pw-metadata"]
        };
        for name in required {
            if !destination.join("tools").join(name).is_file() {
                return Err(format!("prepared {kind} tool is missing: {name}"));
            }
        }
        let mut files = BTreeMap::new();
        inventory(&destination, &destination, &mut files)?;
        storage::write(
            &marker,
            &Prepared {
                kind: kind.into(),
                root: destination.clone(),
                files,
                python,
                python_sha256,
                python_version: python_version.trim().into(),
            },
        )?;
    }
    environment.insert(
        "ACACIA_BENCH_NATIVE_FIXTURE".into(),
        marker.to_string_lossy().into_owned(),
    );
    Ok(())
}

pub(super) fn command(
    program: &Program,
    context: &mut BTreeMap<String, String>,
) -> Result<Option<Command>, String> {
    let Some(marker) = program.environment.get("ACACIA_BENCH_NATIVE_FIXTURE") else {
        return Ok(None);
    };
    let prepared: Prepared = storage::read(Path::new(marker))?;
    let mut actual = BTreeMap::new();
    inventory(&prepared.root, &prepared.root, &mut actual)?;
    actual.remove(Path::new("prepared.json"));
    if actual != prepared.files {
        return Err("prepared native audio fixture changed".into());
    }
    let digest = hash(&serde_json::to_vec(&prepared.files).map_err(|error| error.to_string())?);
    context.insert("native-audio-fixture-sha256".into(), digest);
    let filter = program
        .arguments
        .get(1)
        .ok_or("prepared test filter missing")?;
    if hash(&fs::read(&prepared.python).map_err(|error| error.to_string())?)
        != prepared.python_sha256
    {
        return Err("prepared Python fixture runtime changed; rebuild before measurement".into());
    }
    context.insert("fixture-python-sha256".into(), prepared.python_sha256);
    context.insert("fixture-python-version".into(), prepared.python_version);
    let mut command = Command::new(&prepared.python);
    if prepared.kind == "pulseaudio" {
        command.env("ACACIA_AUDIO_PACTL", prepared.root.join("tools/bin/pactl"));
    }
    command
        .arg(
            prepared
                .root
                .join("fixture")
                .join(&prepared.kind)
                .join("run.py"),
        )
        .arg(if prepared.kind == "pulseaudio" {
            "--sysroot"
        } else {
            "--binaries"
        })
        .arg(prepared.root.join("tools"))
        .arg("--binary")
        .arg(&program.executable)
        .args(["--filter", filter, "--exact"]);
    Ok(Some(command))
}

fn copy_tree(source: &Path, destination: &Path) -> Result<(), String> {
    let metadata = fs::metadata(source).map_err(|error| error.to_string())?;
    if metadata.is_file() {
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::copy(source, destination).map_err(|error| error.to_string())?;
        return Ok(());
    }
    if fs::symlink_metadata(source)
        .map_err(|error| error.to_string())?
        .is_symlink()
    {
        return Err(format!(
            "native fixture directory symlink must be materialized before preparation: {}",
            source.display()
        ));
    }
    fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    for entry in fs::read_dir(source).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        if entry.file_name() == "__pycache__"
            || entry.file_name() == "target"
            || entry.file_name() == ".git"
        {
            continue;
        }
        copy_tree(&entry.path(), &destination.join(entry.file_name()))?;
    }
    Ok(())
}

fn inventory(
    root: &Path,
    path: &Path,
    files: &mut BTreeMap<PathBuf, String>,
) -> Result<(), String> {
    super::test_harness::visit(path, &mut |path| {
        let mut file = fs::File::open(path).map_err(|error| error.to_string())?;
        let mut digest = Sha256::new();
        let mut buffer = [0_u8; 65536];
        loop {
            let size = file.read(&mut buffer).map_err(|error| error.to_string())?;
            if size == 0 {
                break;
            }
            digest.update(&buffer[..size]);
        }
        files.insert(
            path.strip_prefix(root)
                .map_err(|error| error.to_string())?
                .to_owned(),
            digest
                .finalize()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        );
        Ok(())
    })
}
fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

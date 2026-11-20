use std::path::{Path, PathBuf};

use crate::error::BuildError as CliError;

use super::{BuildContext, BuildProfile, workspace_root};

const REQUIRED_WEB_ENTRY_EXPORT: &str = "acacia_runtime_run_web";

#[path = "wasm/audio_thread.rs"]
mod audio_thread;

pub(super) fn run_wasm_bindgen(
    ctx: &BuildContext,
    wasm_path: &Path,
    out_dir: &Path,
) -> Result<(), CliError> {
    let bindgen = resolve_wasm_bindgen_cli(ctx)?;
    let mut command = std::process::Command::new(&bindgen);
    command
        .arg("--target")
        .arg("web")
        .args(wasm_bindgen_profile_args(ctx.profile))
        .arg("--out-dir")
        .arg(out_dir)
        .arg("--out-name")
        .arg("acacia_runtime")
        .arg(wasm_path);
    let output = ctx.run_command(&mut command, "generate browser wasm bindings")?;

    if output.status.success() {
        if ctx.uses_audio_worklet() {
            audio_thread::install(&out_dir.join("acacia_runtime.js"))?;
        }
        // wasm-bindgen restores canonical export names from the crate-suffixed
        // linker symbols, so validate the artifact that the browser will load.
        return require_web_entry_export(&out_dir.join("acacia_runtime_bg.wasm"));
    }

    Err(CliError::Other(format!(
        "{} failed:\n{}",
        bindgen.display(),
        String::from_utf8_lossy(&output.stderr)
    )))
}

fn require_web_entry_export(wasm_path: &Path) -> Result<(), CliError> {
    let bytes = std::fs::read(wasm_path).map_err(|error| {
        CliError::Other(format!(
            "failed to read web artifact {}: {error}",
            wasm_path.display()
        ))
    })?;
    let exports = wasm_function_exports(&bytes).map_err(|error| {
        CliError::Other(format!(
            "failed to inspect web artifact {}: {error}",
            wasm_path.display()
        ))
    })?;
    if exports
        .iter()
        .any(|export| export == REQUIRED_WEB_ENTRY_EXPORT)
    {
        return Ok(());
    }
    Err(CliError::Other(format!(
        "web artifact {} does not export `{REQUIRED_WEB_ENTRY_EXPORT}`; \
         include `acacia-window` in the project dependencies so the browser runtime entry point is linked",
        wasm_path.display()
    )))
}

fn wasm_function_exports(bytes: &[u8]) -> Result<Vec<String>, String> {
    let mut reader = WasmReader::new(bytes);
    if reader.take(4)? != b"\0asm" {
        return Err("invalid WebAssembly magic".to_owned());
    }
    if reader.take(4)? != [1, 0, 0, 0] {
        return Err("unsupported WebAssembly version".to_owned());
    }

    let mut exports = Vec::new();
    let mut saw_export_section = false;
    while !reader.is_empty() {
        let section_id = reader.byte()?;
        let section_len = reader.var_u32()? as usize;
        let section_bytes = reader.take(section_len)?;
        if section_id != 7 {
            continue;
        }
        if saw_export_section {
            return Err("duplicate WebAssembly export section".to_owned());
        }
        saw_export_section = true;
        let mut section = WasmReader::new(section_bytes);
        let export_count = section.var_u32()? as usize;
        for _ in 0..export_count {
            let name_len = section.var_u32()? as usize;
            let name = std::str::from_utf8(section.take(name_len)?)
                .map_err(|_| "WebAssembly export name is not UTF-8".to_owned())?;
            let kind = section.byte()?;
            section.var_u32()?;
            if kind == 0 {
                if exports.iter().any(|existing| existing == name) {
                    return Err(format!("duplicate WebAssembly function export `{name}`"));
                }
                exports.push(name.to_owned());
            }
        }
        if !section.is_empty() {
            return Err("WebAssembly export section has trailing bytes".to_owned());
        }
    }
    Ok(exports)
}

struct WasmReader<'a> {
    remaining: &'a [u8],
}

impl<'a> WasmReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { remaining: bytes }
    }

    fn is_empty(&self) -> bool {
        self.remaining.is_empty()
    }

    fn byte(&mut self) -> Result<u8, String> {
        let Some((&byte, remaining)) = self.remaining.split_first() else {
            return Err("truncated WebAssembly binary".to_owned());
        };
        self.remaining = remaining;
        Ok(byte)
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], String> {
        if self.remaining.len() < len {
            return Err("truncated WebAssembly binary".to_owned());
        }
        let (value, remaining) = self.remaining.split_at(len);
        self.remaining = remaining;
        Ok(value)
    }

    fn var_u32(&mut self) -> Result<u32, String> {
        let mut value = 0_u32;
        for byte_index in 0..5 {
            let byte = self.byte()?;
            if byte_index == 4 && byte & 0xf0 != 0 {
                return Err("WebAssembly varuint32 overflows".to_owned());
            }
            value |= u32::from(byte & 0x7f) << (byte_index * 7);
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err("WebAssembly varuint32 is too long".to_owned())
    }
}

fn wasm_bindgen_profile_args(profile: BuildProfile) -> &'static [&'static str] {
    match profile {
        BuildProfile::Dev => &[],
        BuildProfile::Release => &["--no-typescript"],
    }
}

fn resolve_wasm_bindgen_cli(ctx: &BuildContext) -> Result<PathBuf, CliError> {
    let version = locked_wasm_bindgen_version()?;
    let root = ctx
        .cache_dir
        .join("tools")
        .join("wasm-bindgen")
        .join(&version);
    let binary = root.join("bin").join(wasm_bindgen_binary_name());
    let _lock = lock_wasm_bindgen_install(ctx, &root)?;
    if wasm_bindgen_binary_matches(ctx, &binary, &version)? {
        return Ok(binary);
    }

    eprintln!(
        "  installing wasm-bindgen-cli {version} into {}",
        root.display()
    );
    std::fs::create_dir_all(&root)?;
    let mut command = install_command(&workspace_root(), &root, &version)?;
    let output = ctx.run_command(&mut command, "install wasm-bindgen-cli")?;
    if !output.status.success() {
        return Err(CliError::Other(format!(
            "cargo install wasm-bindgen-cli {version} failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    if wasm_bindgen_binary_matches(ctx, &binary, &version)? {
        Ok(binary)
    } else {
        Err(CliError::Other(format!(
            "installed wasm-bindgen-cli at {} does not report version {version}",
            binary.display()
        )))
    }
}

fn wasm_bindgen_binary_name() -> &'static str {
    if cfg!(windows) {
        "wasm-bindgen.exe"
    } else {
        "wasm-bindgen"
    }
}

fn lock_wasm_bindgen_install(
    ctx: &BuildContext,
    root: &Path,
) -> Result<acacia_file_lock::FileLock, CliError> {
    let should_cancel = || {
        ctx.process_cancellation
            .as_ref()
            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
    };
    acacia_process_supervisor::check_cancellation(
        "lock wasm-bindgen installation",
        ctx.process_deadline,
        &should_cancel,
    )?;
    std::fs::create_dir_all(root)?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("install.lock"))?;
    Ok(acacia_process_supervisor::lock_file(
        lock,
        "lock wasm-bindgen installation",
        ctx.process_deadline,
        &should_cancel,
    )?)
}

fn wasm_bindgen_binary_matches(
    ctx: &BuildContext,
    binary: &Path,
    version: &str,
) -> Result<bool, CliError> {
    if !binary.is_file() {
        return Ok(false);
    }
    let output = ctx.run_command(
        std::process::Command::new(binary).arg("--version"),
        "inspect wasm-bindgen version",
    )?;
    if !output.status.success() {
        return Ok(false);
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout.trim() == format!("wasm-bindgen {version}"))
}

#[derive(serde::Deserialize)]
struct CargoLockFile {
    package: Vec<CargoLockPackage>,
}

#[derive(serde::Deserialize)]
struct CargoLockPackage {
    name: String,
    version: String,
}

fn locked_wasm_bindgen_version() -> Result<String, CliError> {
    let lock_path = workspace_root().join("Cargo.lock");
    let lock_text = std::fs::read_to_string(&lock_path).map_err(|err| {
        CliError::Other(format!(
            "failed to read workspace Cargo.lock at {}: {err}",
            lock_path.display()
        ))
    })?;
    locked_wasm_bindgen_version_from_str(&lock_text)
}

pub(super) fn locked_wasm_bindgen_version_from_str(lock_text: &str) -> Result<String, CliError> {
    let lock: CargoLockFile = toml::from_str(lock_text)
        .map_err(|err| CliError::Other(format!("failed to parse workspace Cargo.lock: {err}")))?;
    lock.package
        .into_iter()
        .find(|package| package.name == "wasm-bindgen")
        .map(|package| package.version)
        .ok_or_else(|| CliError::Other("workspace Cargo.lock has no wasm-bindgen package".into()))
}

#[cfg(test)]
#[path = "../tests/build/wasm/mod.rs"]
mod tests;

fn install_command(
    engine_root: &Path,
    root: &Path,
    version: &str,
) -> Result<std::process::Command, CliError> {
    let mut command = std::process::Command::new("cargo");
    command
        .arg("install")
        .arg("wasm-bindgen-cli")
        .arg("--version")
        .arg(version)
        .arg("--root")
        .arg(root)
        .arg("--locked");
    super::cargo_jobs::apply_cargo_build_settings(&mut command);
    acacia_engine_identity::toolchain::configure(&mut command, engine_root)
        .map_err(CliError::Other)?;
    Ok(command)
}

#[cfg(test)]
#[path = "../tests/build/wasm/toolchain.rs"]
mod toolchain_tests;

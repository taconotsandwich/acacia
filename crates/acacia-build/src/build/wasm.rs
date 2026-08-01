use std::path::{Path, PathBuf};

use crate::error::BuildError as CliError;

use super::{workspace_root, BuildContext, BuildProfile};

const REQUIRED_WEB_ENTRY_EXPORT: &str = "acacia_runtime_run_web";

pub(super) fn run_wasm_bindgen(
    ctx: &BuildContext,
    wasm_path: &Path,
    out_dir: &Path,
) -> Result<(), CliError> {
    require_web_entry_export(wasm_path)?;
    let bindgen = resolve_wasm_bindgen_cli(ctx)?;
    let output = std::process::Command::new(&bindgen)
        .arg("--target")
        .arg("web")
        .args(wasm_bindgen_profile_args(ctx.profile))
        .arg("--out-dir")
        .arg(out_dir)
        .arg("--out-name")
        .arg("acacia_runtime")
        .arg(wasm_path)
        .output()
        .map_err(|err| CliError::Other(format!("failed to run wasm-bindgen: {err}")))?;

    if output.status.success() {
        return Ok(());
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
    if wasm_bindgen_binary_matches(&binary, &version) {
        return Ok(binary);
    }

    eprintln!(
        "  installing wasm-bindgen-cli {version} into {}",
        root.display()
    );
    std::fs::create_dir_all(&root)?;
    let mut command = std::process::Command::new("cargo");
    command
        .arg("install")
        .arg("wasm-bindgen-cli")
        .arg("--version")
        .arg(&version)
        .arg("--root")
        .arg(&root)
        .arg("--locked");
    super::cargo_jobs::append_explicit_jobs(&mut command);
    let status = command
        .status()
        .map_err(|err| CliError::Other(format!("failed to install wasm-bindgen-cli: {err}")))?;
    if !status.success() {
        return Err(CliError::Other(format!(
            "cargo install wasm-bindgen-cli {version} failed"
        )));
    }
    if wasm_bindgen_binary_matches(&binary, &version) {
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

fn wasm_bindgen_binary_matches(binary: &Path, version: &str) -> bool {
    if !binary.is_file() {
        return false;
    }
    let Ok(output) = std::process::Command::new(binary).arg("--version").output() else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout.trim() == format!("wasm-bindgen {version}")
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
mod tests {
    use super::*;

    fn wasm_with_exports(exports: &[(&str, u8)]) -> Vec<u8> {
        let mut export_section = Vec::new();
        push_var_u32(&mut export_section, exports.len() as u32);
        for (name, kind) in exports {
            push_var_u32(&mut export_section, name.len() as u32);
            export_section.extend_from_slice(name.as_bytes());
            export_section.push(*kind);
            export_section.push(0);
        }

        let mut wasm = b"\0asm\x01\0\0\0".to_vec();
        wasm.push(7);
        push_var_u32(&mut wasm, export_section.len() as u32);
        wasm.extend(export_section);
        wasm
    }

    fn push_var_u32(output: &mut Vec<u8>, mut value: u32) {
        loop {
            let mut byte = (value & 0x7f) as u8;
            value >>= 7;
            if value != 0 {
                byte |= 0x80;
            }
            output.push(byte);
            if value == 0 {
                break;
            }
        }
    }

    #[test]
    fn release_wasm_bindgen_omits_typescript_declarations() {
        assert!(wasm_bindgen_profile_args(BuildProfile::Dev).is_empty());
        assert_eq!(
            wasm_bindgen_profile_args(BuildProfile::Release),
            &["--no-typescript"]
        );
    }

    #[test]
    fn wasm_export_parser_finds_the_exact_web_entry_function() {
        let wasm = wasm_with_exports(&[
            ("memory", 2),
            (REQUIRED_WEB_ENTRY_EXPORT, 0),
            ("acacia_web_bridge_alloc", 0),
        ]);

        let exports = wasm_function_exports(&wasm).unwrap();

        assert_eq!(
            exports,
            [REQUIRED_WEB_ENTRY_EXPORT, "acacia_web_bridge_alloc"]
        );
    }

    #[test]
    fn wasm_export_parser_does_not_accept_a_similar_or_non_function_export() {
        let similar = wasm_with_exports(&[("acacia_runtime_run_web_extra", 0)]);
        let wrong_kind = wasm_with_exports(&[(REQUIRED_WEB_ENTRY_EXPORT, 1)]);

        assert!(!wasm_function_exports(&similar)
            .unwrap()
            .iter()
            .any(|name| name == REQUIRED_WEB_ENTRY_EXPORT));
        assert!(!wasm_function_exports(&wrong_kind)
            .unwrap()
            .iter()
            .any(|name| name == REQUIRED_WEB_ENTRY_EXPORT));
    }

    #[test]
    fn wasm_export_parser_does_not_accept_the_name_from_a_custom_section() {
        let mut custom_section = Vec::new();
        push_var_u32(&mut custom_section, 7);
        custom_section.extend_from_slice(b"payload");
        custom_section.extend_from_slice(REQUIRED_WEB_ENTRY_EXPORT.as_bytes());
        let mut wasm = b"\0asm\x01\0\0\0".to_vec();
        wasm.push(0);
        push_var_u32(&mut wasm, custom_section.len() as u32);
        wasm.extend(custom_section);

        assert!(wasm
            .windows(REQUIRED_WEB_ENTRY_EXPORT.len())
            .any(|window| window == REQUIRED_WEB_ENTRY_EXPORT.as_bytes()));
        assert!(wasm_function_exports(&wasm).unwrap().is_empty());
    }

    #[test]
    fn wasm_export_parser_rejects_truncation_overflow_and_duplicate_sections() {
        let mut truncated = wasm_with_exports(&[(REQUIRED_WEB_ENTRY_EXPORT, 0)]);
        truncated.pop();
        assert_eq!(
            wasm_function_exports(&truncated).unwrap_err(),
            "truncated WebAssembly binary"
        );

        let overflow = b"\0asm\x01\0\0\0\x07\x80\x80\x80\x80\x10".to_vec();
        assert_eq!(
            wasm_function_exports(&overflow).unwrap_err(),
            "WebAssembly varuint32 overflows"
        );

        let section = wasm_with_exports(&[(REQUIRED_WEB_ENTRY_EXPORT, 0)]).split_off(8);
        let mut duplicate = b"\0asm\x01\0\0\0".to_vec();
        duplicate.extend_from_slice(&section);
        duplicate.extend_from_slice(&section);
        assert_eq!(
            wasm_function_exports(&duplicate).unwrap_err(),
            "duplicate WebAssembly export section"
        );
    }

    #[test]
    fn missing_web_entry_reports_the_package_contract_without_running_bindgen() {
        let directory = tempfile::tempdir().unwrap();
        let artifact = directory.path().join("game.wasm");
        std::fs::write(&artifact, wasm_with_exports(&[("memory", 2)])).unwrap();

        let error = require_web_entry_export(&artifact).unwrap_err();
        let message = error.to_string();

        assert!(message.contains("does not export `acacia_runtime_run_web`"));
        assert!(message.contains("include `acacia-window`"));
    }

    #[test]
    #[ignore = "requires ACACIA_RUNTIME_WASM_ARTIFACT to name a freshly built runtime wasm \
                artifact; no verifier step sets it yet"]
    fn built_runtime_web_artifact_has_the_exact_function_export() {
        let artifact = std::env::var_os("ACACIA_RUNTIME_WASM_ARTIFACT")
            .expect("ACACIA_RUNTIME_WASM_ARTIFACT must name the built runtime wasm artifact");

        require_web_entry_export(Path::new(&artifact))
            .expect("the built runtime wasm artifact must expose the browser entry function");
    }
}

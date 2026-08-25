use std::path::{Path, PathBuf};

use acacia_asset::Sha256Digest;

use crate::executable_artifact::ExecutableFileIdentity;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::scenario::adapters) struct RetainedRustToolchain {
    cargo: ExecutableFileIdentity,
    rustc: ExecutableFileIdentity,
}

impl RetainedRustToolchain {
    pub(in crate::scenario::adapters) fn capture(
        cargo_path: PathBuf,
        rustc_path: PathBuf,
    ) -> Result<Self, String> {
        Ok(Self {
            cargo: capture_named_tool("Cargo", "cargo", cargo_path)?,
            rustc: capture_named_tool("Rust compiler", "rustc", rustc_path)?,
        })
    }

    pub(in crate::scenario::adapters) fn capture_expected(
        cargo_path: PathBuf,
        rustc_path: PathBuf,
        cargo_byte_length: &str,
        cargo_sha256: &str,
        rustc_byte_length: &str,
        rustc_sha256: &str,
    ) -> Result<Self, String> {
        let expected_cargo =
            ExpectedExecutableContent::parse("retained Cargo", cargo_byte_length, cargo_sha256)?;
        let expected_rustc = ExpectedExecutableContent::parse(
            "retained Rust compiler",
            rustc_byte_length,
            rustc_sha256,
        )?;
        let toolchain = Self::capture(cargo_path, rustc_path)?;
        expected_cargo.validate("retained Cargo", &toolchain.cargo)?;
        expected_rustc.validate("retained Rust compiler", &toolchain.rustc)?;
        Ok(toolchain)
    }

    pub(in crate::scenario::adapters) fn validate_unchanged(&self) -> Result<(), String> {
        self.cargo
            .validate_unchanged()
            .map_err(|error| format!("validate retained Cargo: {error}"))?;
        self.rustc
            .validate_unchanged()
            .map_err(|error| format!("validate retained Rust compiler: {error}"))
    }

    pub(in crate::scenario::adapters) fn cargo_path(&self) -> &Path {
        self.cargo.canonical_path()
    }

    pub(in crate::scenario::adapters) fn rustc_path(&self) -> &Path {
        self.rustc.canonical_path()
    }

    pub(in crate::scenario::adapters) fn command_directories(
        &self,
    ) -> Result<Vec<PathBuf>, String> {
        [
            ("Cargo", self.cargo_path()),
            ("Rust compiler", self.rustc_path()),
        ]
        .into_iter()
        .map(|(name, executable)| {
            executable
                .parent()
                .map(Path::to_path_buf)
                .ok_or_else(|| format!("retained {name} executable has no parent directory"))
        })
        .collect()
    }
}

struct ExpectedExecutableContent {
    byte_length: u64,
    sha256: Sha256Digest,
}

impl ExpectedExecutableContent {
    fn parse(label: &str, byte_length: &str, sha256: &str) -> Result<Self, String> {
        let byte_length = byte_length.parse::<u64>().map_err(|error| {
            format!("{label} build-time byte length `{byte_length}` is invalid: {error}")
        })?;
        if byte_length == 0 {
            return Err(format!("{label} build-time byte length must be positive"));
        }
        let sha256 = Sha256Digest::parse(sha256)
            .map_err(|error| format!("{label} build-time digest is invalid: {error}"))?;
        Ok(Self {
            byte_length,
            sha256,
        })
    }

    fn validate(&self, label: &str, observed: &ExecutableFileIdentity) -> Result<(), String> {
        observed.validate_expected_content(label, self.byte_length, &self.sha256)
    }
}

fn capture_named_tool(
    label: &str,
    binary_name: &str,
    path: PathBuf,
) -> Result<ExecutableFileIdentity, String> {
    let expected_name = format!("{binary_name}{}", std::env::consts::EXE_SUFFIX);
    if path.file_name().and_then(|name| name.to_str()) != Some(expected_name.as_str()) {
        return Err(format!(
            "retained {label} path {} must end with `{expected_name}`",
            path.display()
        ));
    }
    ExecutableFileIdentity::capture(path)
        .map_err(|error| format!("capture retained {label}: {error}"))
}

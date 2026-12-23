use std::collections::HashMap;
use std::path::{Path, PathBuf};

use semver::{Version, VersionReq};
use serde::Deserialize;

use crate::dependency::PackageDependency;
use crate::error::PkgError;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageManifest {
    pub package: PackageSection,

    #[serde(default)]
    pub engine: Option<EngineConstraint>,

    #[serde(default)]
    pub dependencies: HashMap<String, PackageDependency>,

    #[serde(default)]
    pub exports: ExportsSection,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageSection {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub repository: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineConstraint {
    pub acacia: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportsSection {
    #[serde(default)]
    pub assets: Vec<String>,
    #[serde(default)]
    pub worlds: Vec<String>,
    #[serde(default)]
    pub scripts: Vec<String>,
}

impl PackageManifest {
    pub fn from_toml(s: &str) -> Result<Self, PkgError> {
        let manifest: PackageManifest = toml::from_str(s).map_err(|e| PkgError::ManifestParseError {
            path: "package.toml".into(),
            reason: e.to_string(),
        })?;
        manifest.validate(PathBuf::from("package.toml"))?;
        Ok(manifest)
    }

    pub fn load(dir: &Path) -> Result<Self, PkgError> {
        let path = dir.join("package.toml");
        if !path.exists() {
            return Err(PkgError::NotAPackage(dir.to_path_buf()));
        }
        let content = std::fs::read_to_string(&path)?;
        let manifest: PackageManifest = toml::from_str(&content).map_err(|e| PkgError::ManifestParseError {
            path: path.clone(),
            reason: e.to_string(),
        })?;
        manifest.validate(path)?;
        Ok(manifest)
    }

    fn validate(&self, path: PathBuf) -> Result<(), PkgError> {
        validate_package_name(&self.package.name)
            .map_err(|reason| invalid_manifest(&path, format!("package.name {reason}")))?;
        validate_required(&self.package.version, "package.version", &path)?;
        Version::parse(&self.package.version)
            .map_err(|e| invalid_manifest(&path, format!("package.version is not valid semver: {e}")))?;
        validate_optional_url(&self.package.repository, "package.repository", &path)?;

        if let Some(engine) = &self.engine {
            validate_required(&engine.acacia, "engine.acacia", &path)?;
            VersionReq::parse(&engine.acacia)
                .map_err(|e| invalid_manifest(&path, format!("engine.acacia is not a valid semver range: {e}")))?;
        }

        for dep_name in self.dependencies.keys() {
            validate_package_name(dep_name)
                .map_err(|reason| invalid_manifest(&path, format!("dependency name `{dep_name}` {reason}")))?;
        }
        validate_export_patterns("exports.assets", &self.exports.assets, &path)?;
        validate_export_patterns("exports.worlds", &self.exports.worlds, &path)?;
        validate_export_patterns("exports.scripts", &self.exports.scripts, &path)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum PackageNameError {
    #[error("must not be empty")]
    Empty,
    #[error("must not have leading or trailing whitespace")]
    SurroundingWhitespace,
    #[error("must contain only ASCII letters, digits, hyphen, underscore, or dot")]
    InvalidCharacters,
    #[error("must not start with a dot")]
    LeadingDot,
    #[error("must not be a reserved Windows device name (CON, PRN, AUX, NUL, COM1-COM9, LPT1-LPT9)")]
    ReservedDeviceName,
}

/// Windows opens these devices for a file of the same name, whatever its
/// extension, so a package folder can never be called that.
const RESERVED_DEVICE_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
    "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Check that `name` is one plain path segment. Callers join it onto the
/// checkout and cache roots: a separator, `.` or `..` would leave them, a
/// leading dot would reach the roots' own entries such as `.locks`, and a
/// device name would open a device on Windows.
pub fn validate_package_name(name: &str) -> Result<(), PackageNameError> {
    if name.trim().is_empty() {
        return Err(PackageNameError::Empty);
    }
    if name != name.trim() {
        return Err(PackageNameError::SurroundingWhitespace);
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(PackageNameError::InvalidCharacters);
    }
    if name.starts_with('.') {
        return Err(PackageNameError::LeadingDot);
    }
    let stem = name.split('.').next().unwrap_or(name);
    if RESERVED_DEVICE_NAMES
        .iter()
        .any(|reserved| stem.eq_ignore_ascii_case(reserved))
    {
        return Err(PackageNameError::ReservedDeviceName);
    }
    Ok(())
}

/// `validate_package_name` for the code that builds a path from a name.
pub(crate) fn require_package_name(name: &str) -> Result<(), PkgError> {
    validate_package_name(name).map_err(|source| PkgError::InvalidPackageName {
        name: name.to_string(),
        source,
    })
}

fn validate_required(value: &str, field: &str, path: &Path) -> Result<(), PkgError> {
    if value.trim().is_empty() {
        return Err(invalid_manifest(path, format!("{field} must not be empty")));
    }
    Ok(())
}

fn validate_optional_url(value: &str, field: &str, path: &Path) -> Result<(), PkgError> {
    if value.trim().is_empty() {
        return Ok(());
    }
    if value != value.trim() {
        return Err(invalid_manifest(
            path,
            format!("{field} must not have leading or trailing whitespace"),
        ));
    }
    Ok(())
}

fn validate_export_patterns(field: &str, patterns: &[String], path: &Path) -> Result<(), PkgError> {
    for pattern in patterns {
        if pattern.trim().is_empty() {
            return Err(invalid_manifest(path, format!("{field} entries must not be empty")));
        }
        if pattern != pattern.trim() {
            return Err(invalid_manifest(
                path,
                format!("{field} entry `{pattern}` must not have leading or trailing whitespace"),
            ));
        }
        if Path::new(pattern).is_absolute() || pattern.split(['/', '\\']).any(|component| component == "..") {
            return Err(invalid_manifest(
                path,
                format!("{field} entry `{pattern}` must stay inside the package"),
            ));
        }
    }
    Ok(())
}

fn invalid_manifest(path: &Path, reason: String) -> PkgError {
    PkgError::InvalidManifest {
        path: path.to_path_buf(),
        reason,
    }
}

#[cfg(test)]
#[path = "tests/manifest/mod.rs"]
mod tests;

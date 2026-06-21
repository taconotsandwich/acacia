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
        let manifest: PackageManifest =
            toml::from_str(s).map_err(|e| PkgError::ManifestParseError {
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
        let manifest: PackageManifest =
            toml::from_str(&content).map_err(|e| PkgError::ManifestParseError {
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
        Version::parse(&self.package.version).map_err(|e| {
            invalid_manifest(&path, format!("package.version is not valid semver: {e}"))
        })?;
        validate_optional_url(&self.package.repository, "package.repository", &path)?;

        if let Some(engine) = &self.engine {
            validate_required(&engine.acacia, "engine.acacia", &path)?;
            VersionReq::parse(&engine.acacia).map_err(|e| {
                invalid_manifest(
                    &path,
                    format!("engine.acacia is not a valid semver range: {e}"),
                )
            })?;
        }

        for dep_name in self.dependencies.keys() {
            validate_package_name(dep_name).map_err(|reason| {
                invalid_manifest(&path, format!("dependency name `{dep_name}` {reason}"))
            })?;
        }
        validate_export_patterns("exports.assets", &self.exports.assets, &path)?;
        validate_export_patterns("exports.worlds", &self.exports.worlds, &path)?;
        validate_export_patterns("exports.scripts", &self.exports.scripts, &path)?;
        Ok(())
    }
}

pub fn validate_package_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("must not be empty".to_string());
    }
    if name != name.trim() {
        return Err("must not have leading or trailing whitespace".to_string());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(
            "must contain only ASCII letters, digits, hyphen, underscore, or dot".to_string(),
        );
    }
    Ok(())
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
            return Err(invalid_manifest(
                path,
                format!("{field} entries must not be empty"),
            ));
        }
        if pattern != pattern.trim() {
            return Err(invalid_manifest(
                path,
                format!("{field} entry `{pattern}` must not have leading or trailing whitespace"),
            ));
        }
        if Path::new(pattern).is_absolute()
            || pattern
                .split(['/', '\\'])
                .any(|component| component == "..")
        {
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
mod tests {
    use super::*;

    #[test]
    fn parse_pixel_fx_example() {
        let toml_str = r#"
[package]
name = "pixel-fx"
version = "0.3.1"
description = "Retro pixel art post-processing effects"
authors = ["Studio Acacia"]
license = "MIT"
repository = "https://github.com/studio-acacia/pixel-fx"

[engine]
acacia = ">=0.2.0, <1.0.0"

[dependencies]
shader-utils = { git = "https://github.com/studio-acacia/shader-utils", tag = "v1.0.0" }

[exports]
assets = ["assets/**"]
worlds = ["node_assets/**/*.acacia"]
scripts = ["dotnet/PixelFx/**/*.cs"]
"#;
        let manifest = PackageManifest::from_toml(toml_str).unwrap();
        assert_eq!(manifest.package.name, "pixel-fx");
        assert_eq!(manifest.package.version, "0.3.1");
        assert_eq!(
            manifest.package.description,
            "Retro pixel art post-processing effects"
        );
        assert_eq!(manifest.package.authors, vec!["Studio Acacia"]);
        assert_eq!(manifest.package.license, "MIT");
        assert_eq!(manifest.engine.as_ref().unwrap().acacia, ">=0.2.0, <1.0.0");
        assert_eq!(manifest.dependencies.len(), 1);
        assert!(manifest.dependencies.contains_key("shader-utils"));
        assert_eq!(manifest.exports.assets, vec!["assets/**"]);
        assert_eq!(manifest.exports.worlds, vec!["node_assets/**/*.acacia"]);
        assert_eq!(manifest.exports.scripts, vec!["dotnet/PixelFx/**/*.cs"]);
    }

    #[test]
    fn missing_package_name_fails() {
        let toml_str = r#"
[package]
version = "1.0.0"
"#;
        let result = PackageManifest::from_toml(toml_str);
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("package.toml"), "error: {err}");
    }

    #[test]
    fn minimal_manifest() {
        let toml_str = r#"
[package]
name = "foo"
version = "0.1.0"
"#;
        let manifest = PackageManifest::from_toml(toml_str).unwrap();
        assert_eq!(manifest.package.name, "foo");
        assert!(manifest.engine.is_none());
        assert!(manifest.dependencies.is_empty());
        assert!(manifest.exports.assets.is_empty());
    }

    #[test]
    fn invalid_package_name_fails() {
        let toml_str = r#"
[package]
name = "bad package"
version = "0.1.0"
"#;
        let result = PackageManifest::from_toml(toml_str);
        assert!(matches!(
            result.unwrap_err(),
            PkgError::InvalidManifest { .. }
        ));
    }

    #[test]
    fn invalid_package_version_fails() {
        let toml_str = r#"
[package]
name = "test-pkg"
version = "latest"
"#;
        let result = PackageManifest::from_toml(toml_str);
        assert!(matches!(
            result.unwrap_err(),
            PkgError::InvalidManifest { .. }
        ));
    }

    #[test]
    fn unknown_manifest_fields_fail() {
        let toml_str = r#"
[package]
name = "test-pkg"
version = "0.1.0"
renamed_to = "other"
"#;
        let result = PackageManifest::from_toml(toml_str);
        assert!(matches!(
            result.unwrap_err(),
            PkgError::ManifestParseError { .. }
        ));
    }

    #[test]
    fn invalid_export_pattern_fails() {
        let toml_str = r#"
[package]
name = "test-pkg"
version = "0.1.0"

[exports]
assets = ["../outside/**"]
"#;
        let result = PackageManifest::from_toml(toml_str);
        assert!(matches!(
            result.unwrap_err(),
            PkgError::InvalidManifest { .. }
        ));
    }

    #[test]
    fn load_missing_package_toml() {
        let dir = tempfile::tempdir().unwrap();
        let result = PackageManifest::load(dir.path());
        assert!(matches!(result.unwrap_err(), PkgError::NotAPackage(_)));
    }

    #[test]
    fn load_from_disk() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("package.toml"),
            r#"
[package]
name = "test-pkg"
version = "1.0.0"
"#,
        )
        .unwrap();
        let manifest = PackageManifest::load(dir.path()).unwrap();
        assert_eq!(manifest.package.name, "test-pkg");
    }
}

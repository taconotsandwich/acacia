use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;

use crate::dependency::PackageDependency;
use crate::error::PkgError;

#[derive(Debug, Deserialize)]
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
    #[serde(default)]
    pub renamed_to: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct EngineConstraint {
    pub acacia: String,
}

#[derive(Debug, Default, Deserialize)]
pub struct ExportsSection {
    #[serde(default)]
    pub assets: Vec<String>,
    #[serde(default)]
    pub scenes: Vec<String>,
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
        Ok(manifest)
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
scenes = ["prefabs/**/*.acacia"]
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
        assert_eq!(manifest.exports.scenes, vec!["prefabs/**/*.acacia"]);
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

    #[test]
    fn renamed_to_field() {
        let toml_str = r#"
[package]
name = "old-name"
version = "1.0.0"
renamed_to = "new-name"
"#;
        let manifest = PackageManifest::from_toml(toml_str).unwrap();
        assert_eq!(manifest.package.renamed_to.as_deref(), Some("new-name"));
    }
}

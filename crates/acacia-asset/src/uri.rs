use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use acacia_core::AssetId;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

/// Errors that can occur when parsing or resolving asset URI keys.
#[derive(Debug, thiserror::Error)]
pub enum AssetUriError {
    #[error("missing supported asset scheme in URI: {0}")]
    MissingScheme(String),

    #[error("invalid URI path (empty after scheme): {0}")]
    EmptyPath(String),

    #[error("path traversal detected in URI: {0}")]
    PathTraversal(String),

    #[error("invalid path component in URI: {0}")]
    InvalidPath(String),

    #[error("invalid package asset key, expected pkg://<package>/<path>: {0}")]
    InvalidPackageKey(String),

    #[error("asset key contains leading or trailing whitespace: {0}")]
    Whitespace(String),

    #[error("asset key contains a control character: {0}")]
    ControlCharacter(String),

    #[error("asset key is not in canonical URI form: {0}")]
    NonCanonical(String),
}

const PROJECT_SCHEME: &str = "project://";
const PACKAGE_SCHEME: &str = "pkg://";
const BUILTIN_SCHEME: &str = "builtin://";
const ASSET_ID_URI_PREFIX: &str = "acacia://asset/";

/// Canonical authoring identity for an asset.
///
/// Runtime identity remains [`AssetId`]. The key is a readable, source-level
/// URI that lets editor/build/package tooling agree on what an asset means:
/// `project://assets/foo.png`, `pkg://pixel-fx/effects/bloom.wgsl`, or
/// `builtin://mesh/cube`. Subassets use URL fragments, e.g.
/// `project://assets/model.glb#mesh/Main`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AssetKey(String);

impl AssetKey {
    pub fn parse(raw: impl Into<String>) -> Result<Self, AssetUriError> {
        let raw = raw.into();
        if raw.trim() != raw {
            return Err(AssetUriError::Whitespace(raw));
        }
        if raw.chars().any(char::is_control) {
            return Err(AssetUriError::ControlCharacter(raw));
        }

        if let Some(rest) = raw.strip_prefix(PROJECT_SCHEME) {
            let (path, fragment) = split_fragment(rest);
            let path = require_canonical_path(path, &raw)?;
            let fragment = require_canonical_fragment(fragment, &raw)?;
            return Ok(Self(format_key(PROJECT_SCHEME, &path, fragment.as_deref())));
        }

        if let Some(rest) = raw.strip_prefix(PACKAGE_SCHEME) {
            let (package, path) = rest
                .split_once('/')
                .ok_or_else(|| AssetUriError::InvalidPackageKey(raw.clone()))?;
            if package.is_empty() || path.is_empty() {
                return Err(AssetUriError::InvalidPackageKey(raw));
            }
            validate_package_name(package, &raw)?;
            let (path, fragment) = split_fragment(path);
            let path = require_canonical_path(path, &raw)?;
            let fragment = require_canonical_fragment(fragment, &raw)?;
            return Ok(Self(format!(
                "{PACKAGE_SCHEME}{package}/{}{}",
                path,
                fragment
                    .as_deref()
                    .map(|fragment| format!("#{fragment}"))
                    .unwrap_or_default()
            )));
        }

        if let Some(rest) = raw.strip_prefix(BUILTIN_SCHEME) {
            let (path, fragment) = split_fragment(rest);
            let path = require_canonical_path(path, &raw)?;
            let fragment = require_canonical_fragment(fragment, &raw)?;
            return Ok(Self(format_key(BUILTIN_SCHEME, &path, fragment.as_deref())));
        }

        Err(AssetUriError::MissingScheme(raw))
    }

    pub fn project(path: impl AsRef<str>) -> Result<Self, AssetUriError> {
        let original = path.as_ref();
        let (path, fragment) = split_fragment(original);
        let normalized = normalize_constructor_path(path, original)?;
        let key_path = if normalized == "assets" || normalized.starts_with("assets/") {
            normalized
        } else {
            format!("assets/{normalized}")
        };
        let fragment = normalize_optional_fragment(fragment, original)?;
        Self::parse(format_key(PROJECT_SCHEME, &key_path, fragment.as_deref()))
    }

    pub fn package(package: impl AsRef<str>, path: impl AsRef<str>) -> Result<Self, AssetUriError> {
        let package = package.as_ref();
        validate_package_name(package, package)?;
        let original = path.as_ref();
        let (path, fragment) = split_fragment(original);
        let normalized = normalize_constructor_path(path, original)?;
        let fragment = normalize_optional_fragment(fragment, original)?;
        Self::parse(format!(
            "{PACKAGE_SCHEME}{package}/{}{}",
            normalized,
            fragment
                .as_deref()
                .map(|fragment| format!("#{fragment}"))
                .unwrap_or_default()
        ))
    }

    pub fn builtin(path: impl AsRef<str>) -> Result<Self, AssetUriError> {
        let original = path.as_ref();
        let (path, fragment) = split_fragment(original);
        let normalized = normalize_constructor_path(path, original)?;
        let fragment = normalize_optional_fragment(fragment, original)?;
        Self::parse(format_key(BUILTIN_SCHEME, &normalized, fragment.as_deref()))
    }

    pub fn with_subasset(&self, subasset_key: impl AsRef<str>) -> Result<Self, AssetUriError> {
        let base = self.without_fragment();
        let fragment = normalize_constructor_path(subasset_key.as_ref(), subasset_key.as_ref())?;
        Self::parse(format!("{base}#{fragment}"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn scheme(&self) -> &'static str {
        if self.0.starts_with(PROJECT_SCHEME) {
            "project"
        } else if self.0.starts_with(PACKAGE_SCHEME) {
            "pkg"
        } else {
            "builtin"
        }
    }

    pub fn package_name(&self) -> Option<&str> {
        let rest = self.0.strip_prefix(PACKAGE_SCHEME)?;
        rest.split_once('/').map(|(package, _)| package)
    }

    pub fn path_without_scheme(&self) -> &str {
        let rest = self
            .0
            .strip_prefix(PROJECT_SCHEME)
            .or_else(|| self.0.strip_prefix(BUILTIN_SCHEME))
            .or_else(|| self.0.strip_prefix(PACKAGE_SCHEME))
            .unwrap_or(self.0.as_str());
        rest.split_once('#').map(|(path, _)| path).unwrap_or(rest)
    }

    pub fn fragment(&self) -> Option<&str> {
        self.0.split_once('#').map(|(_, fragment)| fragment)
    }

    pub fn deterministic_id(&self) -> AssetId {
        let name = format!("{ASSET_ID_URI_PREFIX}{}", self.as_str());
        AssetId::from_uuid(Uuid::new_v5(&Uuid::NAMESPACE_URL, name.as_bytes()))
    }

    pub fn subasset_id(&self, parent_id: AssetId) -> Option<AssetId> {
        let fragment = self.fragment()?;
        let name = format!("{ASSET_ID_URI_PREFIX}{parent_id}#{fragment}");
        Some(AssetId::from_uuid(Uuid::new_v5(
            &Uuid::NAMESPACE_URL,
            name.as_bytes(),
        )))
    }

    fn without_fragment(&self) -> &str {
        self.0
            .split_once('#')
            .map(|(base, _)| base)
            .unwrap_or(self.0.as_str())
    }
}

impl fmt::Display for AssetKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Serialize for AssetKey {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for AssetKey {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        AssetKey::parse(raw).map_err(serde::de::Error::custom)
    }
}

impl FromStr for AssetKey {
    type Err = AssetUriError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

fn format_key(scheme: &str, path: &str, fragment: Option<&str>) -> String {
    match fragment {
        Some(fragment) => format!("{scheme}{path}#{fragment}"),
        None => format!("{scheme}{path}"),
    }
}

fn split_fragment(value: &str) -> (&str, Option<&str>) {
    value
        .split_once('#')
        .map(|(path, fragment)| (path, Some(fragment)))
        .unwrap_or((value, None))
}

fn normalize_optional_fragment(
    fragment: Option<&str>,
    original: &str,
) -> Result<Option<String>, AssetUriError> {
    fragment
        .map(|fragment| {
            if fragment.contains('#') {
                return Err(AssetUriError::InvalidPath(original.to_string()));
            }
            normalize_asset_path(fragment, original)
        })
        .transpose()
}

fn require_canonical_fragment(
    fragment: Option<&str>,
    original: &str,
) -> Result<Option<String>, AssetUriError> {
    fragment
        .map(|fragment| {
            if fragment.contains('#') {
                return Err(AssetUriError::InvalidPath(original.to_string()));
            }
            require_canonical_path(fragment, original)
        })
        .transpose()
}

fn require_canonical_path(path: &str, original: &str) -> Result<String, AssetUriError> {
    let normalized = normalize_asset_path(path, original)?;
    if normalized != path {
        return Err(AssetUriError::NonCanonical(original.to_string()));
    }
    Ok(normalized)
}

fn normalize_constructor_path(path: &str, original: &str) -> Result<String, AssetUriError> {
    normalize_asset_path(path.replace('\\', "/").trim_start_matches('/'), original)
}

fn normalize_asset_path(path: impl AsRef<str>, original: &str) -> Result<String, AssetUriError> {
    let path = path.as_ref().replace('\\', "/");
    if path.is_empty() {
        return Err(AssetUriError::EmptyPath(original.to_string()));
    }
    if path.starts_with('/') {
        return Err(AssetUriError::InvalidPath(original.to_string()));
    }

    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err(AssetUriError::PathTraversal(original.to_string())),
            part => parts.push(part),
        }
    }

    if parts.is_empty() {
        return Err(AssetUriError::EmptyPath(original.to_string()));
    }

    Ok(parts.join("/"))
}

fn validate_package_name(package: &str, original: &str) -> Result<(), AssetUriError> {
    if package.is_empty()
        || package
            .chars()
            .any(|c| c == '/' || c == '\\' || c == '#' || c == ':')
    {
        return Err(AssetUriError::InvalidPackageKey(original.to_string()));
    }
    Ok(())
}

/// Resolve a project asset URI to an absolute filesystem path.
///
/// Only canonical `project://` URIs are accepted.
pub fn resolve_assets_uri(project_root: &Path, uri: &str) -> Result<PathBuf, AssetUriError> {
    let key = AssetKey::parse(uri)?;
    if key.scheme() != "project" {
        return Err(AssetUriError::MissingScheme(uri.to_string()));
    }
    Ok(project_root.join(key.path_without_scheme()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_key_round_trips() {
        let key = AssetKey::project("textures/grass.png").unwrap();
        assert_eq!(key.as_str(), "project://assets/textures/grass.png");
        assert_eq!(key.scheme(), "project");
        assert_eq!(key.path_without_scheme(), "assets/textures/grass.png");
    }

    #[test]
    fn parser_rejects_noncanonical_project_spellings() {
        let from_constructor = AssetKey::project("/textures\\rock.png").unwrap();
        assert_eq!(
            from_constructor.as_str(),
            "project://assets/textures/rock.png"
        );
        assert!(matches!(
            AssetKey::parse("project://assets/./textures//rock.png"),
            Err(AssetUriError::NonCanonical(_))
        ));
    }

    #[test]
    fn package_key_extracts_package_name() {
        let key = AssetKey::package("pixel-fx", "effects/bloom.wgsl").unwrap();
        assert_eq!(key.as_str(), "pkg://pixel-fx/effects/bloom.wgsl");
        assert_eq!(key.package_name(), Some("pixel-fx"));
        assert_eq!(key.path_without_scheme(), "pixel-fx/effects/bloom.wgsl");
    }

    #[test]
    fn subasset_fragment_is_preserved() {
        let key = AssetKey::project("assets/model.glb")
            .unwrap()
            .with_subasset("mesh/Main")
            .unwrap();
        assert_eq!(key.as_str(), "project://assets/model.glb#mesh/Main");
        assert_eq!(key.fragment(), Some("mesh/Main"));
    }

    #[test]
    fn subasset_fragment_rejects_traversal() {
        let result = AssetKey::project("assets/model.glb")
            .unwrap()
            .with_subasset("../secret");
        assert!(matches!(result, Err(AssetUriError::PathTraversal(_))));
    }

    #[test]
    fn deterministic_id_is_stable() {
        let key = AssetKey::package("pixel-fx", "effects/bloom.wgsl").unwrap();
        assert_eq!(key.deterministic_id(), key.deterministic_id());
    }

    #[test]
    fn rejects_path_traversal() {
        let result = AssetKey::parse("project://assets/../secret.txt");
        assert!(matches!(result, Err(AssetUriError::PathTraversal(_))));
    }

    #[test]
    fn resolves_new_project_uri() {
        let root = Path::new("/home/user/my_project");
        let result = resolve_assets_uri(root, "project://assets/textures/grass.png").unwrap();
        assert_eq!(
            result,
            PathBuf::from("/home/user/my_project/assets/textures/grass.png")
        );
    }

    #[test]
    fn rejects_legacy_assets_uri() {
        let root = Path::new("/home/user/my_project");
        assert!(resolve_assets_uri(root, "assets://textures/grass.png").is_err());
    }
}

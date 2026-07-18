use std::path::{Path, PathBuf};

use crate::catalog;
use crate::resolution::{
    resolve_engine_packages_for_context, EnginePackageError, PackageResolutionContext,
    ResolvedEnginePackages,
};
use crate::{EnginePackageDomain, EnginePackageKind};

pub const EDITOR_BUILD_PROFILE_SCHEMA_V1: u32 = 1;
pub const EDITOR_BUILD_PROFILE_DIR: &str = "crates/acacia-engine-packages/profiles/editor";

const BUNDLED_EDITOR_BUILD_PROFILES: &[(&str, &str)] = &[
    ("2d", include_str!("../profiles/editor/2d.toml")),
    ("3d", include_str!("../profiles/editor/3d.toml")),
    ("core", include_str!("../profiles/editor/core.toml")),
    (
        "editor-core",
        include_str!("../profiles/editor/editor-core.toml"),
    ),
    ("full", include_str!("../profiles/editor/full.toml")),
    ("headless", include_str!("../profiles/editor/headless.toml")),
];

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditorBuildProfile {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub packages: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedEditorBuildProfile {
    pub profile: EditorBuildProfile,
    pub packages: ResolvedEnginePackages,
}

#[derive(Debug, thiserror::Error)]
pub enum EditorBuildProfileError {
    #[error("failed to read editor build profile {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },

    #[error("failed to parse editor build profile {path}: {source}")]
    Parse {
        path: String,
        source: toml::de::Error,
    },

    #[error("editor build profile '{id}' uses schema {actual}; expected {expected}")]
    UnsupportedSchema {
        id: String,
        actual: u32,
        expected: u32,
    },

    #[error("editor build profile id '{0}' is invalid")]
    InvalidId(String),

    #[error("editor build profile file {path} declares id '{id}', expected '{expected}'")]
    FileIdMismatch {
        path: String,
        id: String,
        expected: String,
    },

    #[error("editor build profile '{profile_id}' lists '*' more than once")]
    DuplicateWildcard { profile_id: String },

    #[error("editor build profile '{profile_id}' has an empty name")]
    EmptyName { profile_id: String },

    #[error("editor build profile '{0}' was not found")]
    MissingProfile(String),

    #[error("{0}")]
    EnginePackages(#[from] EnginePackageError),
}

pub fn editor_build_profile_root(workspace_root: &Path) -> PathBuf {
    workspace_root.join(EDITOR_BUILD_PROFILE_DIR)
}

pub fn load_editor_build_profile(
    path: impl AsRef<Path>,
) -> Result<EditorBuildProfile, EditorBuildProfileError> {
    let path = path.as_ref();
    let text = std::fs::read_to_string(path).map_err(|source| EditorBuildProfileError::Read {
        path: path.display().to_string(),
        source,
    })?;
    let profile = parse_editor_build_profile(&text, &path.display().to_string())?;
    if let Some(expected) = path.file_stem().and_then(|stem| stem.to_str()) {
        if profile.id != expected {
            return Err(EditorBuildProfileError::FileIdMismatch {
                path: path.display().to_string(),
                id: profile.id.clone(),
                expected: expected.to_string(),
            });
        }
    }
    Ok(profile)
}

fn parse_editor_build_profile(
    text: &str,
    path: &str,
) -> Result<EditorBuildProfile, EditorBuildProfileError> {
    let profile: EditorBuildProfile =
        toml::from_str(text).map_err(|source| EditorBuildProfileError::Parse {
            path: path.to_string(),
            source,
        })?;
    validate_editor_build_profile(&profile)?;
    Ok(profile)
}

pub fn load_bundled_editor_build_profile(
    id: &str,
) -> Result<EditorBuildProfile, EditorBuildProfileError> {
    if !is_valid_editor_profile_id(id) {
        return Err(EditorBuildProfileError::InvalidId(id.to_string()));
    }
    let Some((_, text)) = BUNDLED_EDITOR_BUILD_PROFILES
        .iter()
        .find(|(profile_id, _)| *profile_id == id)
    else {
        return Err(EditorBuildProfileError::MissingProfile(id.to_string()));
    };
    let profile =
        parse_editor_build_profile(text, &format!("{EDITOR_BUILD_PROFILE_DIR}/{id}.toml"))?;
    if profile.id != id {
        return Err(EditorBuildProfileError::FileIdMismatch {
            path: format!("{EDITOR_BUILD_PROFILE_DIR}/{id}.toml"),
            id: profile.id,
            expected: id.to_string(),
        });
    }
    Ok(profile)
}

pub fn list_bundled_editor_build_profiles(
) -> Result<Vec<EditorBuildProfile>, EditorBuildProfileError> {
    let mut profiles = BUNDLED_EDITOR_BUILD_PROFILES
        .iter()
        .map(|(id, text)| {
            let profile =
                parse_editor_build_profile(text, &format!("{EDITOR_BUILD_PROFILE_DIR}/{id}.toml"))?;
            if profile.id != *id {
                return Err(EditorBuildProfileError::FileIdMismatch {
                    path: format!("{EDITOR_BUILD_PROFILE_DIR}/{id}.toml"),
                    id: profile.id,
                    expected: (*id).to_string(),
                });
            }
            Ok(profile)
        })
        .collect::<Result<Vec<_>, _>>()?;
    profiles.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(profiles)
}

pub fn load_named_editor_build_profile(
    profile_root: &Path,
    id: &str,
) -> Result<EditorBuildProfile, EditorBuildProfileError> {
    if !is_valid_editor_profile_id(id) {
        return Err(EditorBuildProfileError::InvalidId(id.to_string()));
    }
    let path = profile_root.join(format!("{id}.toml"));
    if !path.exists() {
        return Err(EditorBuildProfileError::MissingProfile(id.to_string()));
    }
    load_editor_build_profile(path)
}

pub fn list_editor_build_profiles(
    profile_root: &Path,
) -> Result<Vec<EditorBuildProfile>, EditorBuildProfileError> {
    let mut profiles = Vec::new();
    let entries =
        std::fs::read_dir(profile_root).map_err(|source| EditorBuildProfileError::Read {
            path: profile_root.display().to_string(),
            source,
        })?;
    for entry in entries {
        let entry = entry.map_err(|source| EditorBuildProfileError::Read {
            path: profile_root.display().to_string(),
            source,
        })?;
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("toml") {
            profiles.push(load_editor_build_profile(path)?);
        }
    }
    profiles.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(profiles)
}

pub fn resolve_editor_build_profile(
    profile_root: &Path,
    id: &str,
) -> Result<ResolvedEditorBuildProfile, EditorBuildProfileError> {
    let profile = load_named_editor_build_profile(profile_root, id)?;
    resolve_loaded_editor_build_profile(profile)
}

pub fn resolve_bundled_editor_build_profile(
    id: &str,
) -> Result<ResolvedEditorBuildProfile, EditorBuildProfileError> {
    let profile = load_bundled_editor_build_profile(id)?;
    resolve_loaded_editor_build_profile(profile)
}

pub fn resolve_loaded_editor_build_profile(
    profile: EditorBuildProfile,
) -> Result<ResolvedEditorBuildProfile, EditorBuildProfileError> {
    let packages = resolve_engine_packages_for_context(
        PackageResolutionContext::EditorBuild,
        expand_editor_profile_packages(&profile)?,
    )?;
    Ok(ResolvedEditorBuildProfile { profile, packages })
}

pub fn resolve_custom_editor_build_packages<I, S>(
    packages: I,
) -> Result<ResolvedEnginePackages, EditorBuildProfileError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    resolve_engine_packages_for_context(PackageResolutionContext::EditorBuild, packages)
        .map_err(EditorBuildProfileError::from)
}

fn validate_editor_build_profile(
    profile: &EditorBuildProfile,
) -> Result<(), EditorBuildProfileError> {
    if profile.schema != EDITOR_BUILD_PROFILE_SCHEMA_V1 {
        return Err(EditorBuildProfileError::UnsupportedSchema {
            id: profile.id.clone(),
            actual: profile.schema,
            expected: EDITOR_BUILD_PROFILE_SCHEMA_V1,
        });
    }
    if !is_valid_editor_profile_id(&profile.id) {
        return Err(EditorBuildProfileError::InvalidId(profile.id.clone()));
    }
    if profile.name.trim().is_empty() {
        return Err(EditorBuildProfileError::EmptyName {
            profile_id: profile.id.clone(),
        });
    }
    Ok(())
}

fn expand_editor_profile_packages(
    profile: &EditorBuildProfile,
) -> Result<Vec<String>, EditorBuildProfileError> {
    let mut expanded = Vec::new();
    let mut expanded_wildcard = false;
    for package in &profile.packages {
        if package == "*" {
            if expanded_wildcard {
                return Err(EditorBuildProfileError::DuplicateWildcard {
                    profile_id: profile.id.clone(),
                });
            }
            expanded_wildcard = true;
            expanded.extend(
                catalog()
                    .iter()
                    .filter(|spec| {
                        spec.kind == EnginePackageKind::Optional
                            && spec.domain != EnginePackageDomain::Editor
                    })
                    .map(|spec| spec.id.to_string()),
            );
        } else {
            expanded.push(package.clone());
        }
    }
    Ok(expanded)
}

fn is_valid_editor_profile_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_build_profile_without_template_metadata() {
        let profile = parse_editor_build_profile(
            r#"
            schema = 1
            id = "core"
            name = "Core"
            packages = []
            "#,
            "core.toml",
        )
        .unwrap();

        assert_eq!(profile.id, "core");
    }

    #[test]
    fn rejects_template_metadata() {
        assert!(parse_editor_build_profile(
            r#"
            schema = 1
            id = "3d"
            name = "3D Editor"
            packages = []

            [template]
            label = "3D"
            order = 0
            "#,
            "3d.toml",
        )
        .is_err());
    }
}

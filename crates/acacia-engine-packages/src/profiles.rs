use std::path::{Path, PathBuf};

use crate::catalog;
use crate::platform::host_platform_package_id;
use crate::resolution::{
    resolve_engine_packages_for_context, EnginePackageError, PackageResolutionContext,
    ResolvedEnginePackages,
};
use crate::{EnginePackageDomain, EnginePackageKind};

pub const EDITOR_BUILD_PROFILE_SCHEMA: u32 = 1;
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
pub struct EditorBuildProfile {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub packages: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<EditorBuildProfileTemplate>,
}

/// New-project template metadata for an editor build profile. Profiles without
/// this table (e.g. `editor-core`, `full`) are build-only presets and are not
/// offered as new-project templates.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EditorBuildProfileTemplate {
    pub label: String,
    pub order: u32,
}

/// A new-project template as surfaced to launcher, editor-shell, and CLI
/// callers. Derived from the bundled editor build profiles' `[template]`
/// tables so template identity has a single source of truth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplatePreset {
    pub id: String,
    pub label: String,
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

    #[error("editor build profile '{profile_id}' has an empty template label")]
    EmptyTemplateLabel { profile_id: String },

    #[error("editor build profiles '{first}' and '{second}' both declare template order {order}")]
    DuplicateTemplateOrder {
        order: u32,
        first: String,
        second: String,
    },

    #[error("no bundled editor build profile declares a [template] table")]
    NoTemplatePresets,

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

/// New-project templates derived from the bundled editor build profiles'
/// `[template]` tables, sorted by `order` then `id`. Profiles without a
/// `[template]` table (e.g. `editor-core`, `full`) are excluded.
pub fn bundled_template_presets() -> Result<Vec<TemplatePreset>, EditorBuildProfileError> {
    template_presets_from_profiles(list_bundled_editor_build_profiles()?)
}

fn template_presets_from_profiles(
    profiles: Vec<EditorBuildProfile>,
) -> Result<Vec<TemplatePreset>, EditorBuildProfileError> {
    let mut ordered = Vec::new();
    for profile in profiles {
        let Some(template) = profile.template else {
            continue;
        };
        if let Some((_, _, first_id)) = ordered
            .iter()
            .find(|(order, _, _): &&(u32, String, String)| *order == template.order)
        {
            return Err(EditorBuildProfileError::DuplicateTemplateOrder {
                order: template.order,
                first: first_id.clone(),
                second: profile.id,
            });
        }
        ordered.push((template.order, template.label, profile.id));
    }

    ordered.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.2.cmp(&right.2)));
    Ok(ordered
        .into_iter()
        .map(|(_, label, id)| TemplatePreset { id, label })
        .collect())
}

/// The package set a new project scaffolded from template `id` starts with:
/// the template profile's project-runtime packages plus the host platform target
/// for package-bearing templates. The bare `core` template intentionally stays
/// empty: `acacia-core` is required implicitly and there is no platform Build UI
/// to seed for an engine-toolchain-only project.
pub fn template_project_packages(id: &str) -> Result<Vec<String>, EditorBuildProfileError> {
    let mut packages = resolve_bundled_editor_build_profile(id)?.profile.packages;
    packages.retain(|package| {
        package != "*"
            && crate::package_spec(package)
                .map_or(true, |spec| spec.domain != EnginePackageDomain::Editor)
    });
    if !packages.is_empty() {
        let host = host_platform_package_id();
        if !packages.iter().any(|package| package == host) {
            packages.push(host.to_string());
        }
    }
    Ok(packages)
}

/// The default new-project template id: the first bundled template preset by
/// `order`. Errors if no bundled profile declares a `[template]` table.
pub fn default_template_id() -> Result<String, EditorBuildProfileError> {
    bundled_template_presets()?
        .into_iter()
        .next()
        .map(|preset| preset.id)
        .ok_or(EditorBuildProfileError::NoTemplatePresets)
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
    if profile.schema != EDITOR_BUILD_PROFILE_SCHEMA {
        return Err(EditorBuildProfileError::UnsupportedSchema {
            id: profile.id.clone(),
            actual: profile.schema,
            expected: EDITOR_BUILD_PROFILE_SCHEMA,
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
    if let Some(template) = &profile.template {
        if template.label.trim().is_empty() {
            return Err(EditorBuildProfileError::EmptyTemplateLabel {
                profile_id: profile.id.clone(),
            });
        }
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

    fn profile_with_template(id: &str, label: &str, order: u32) -> EditorBuildProfile {
        EditorBuildProfile {
            schema: EDITOR_BUILD_PROFILE_SCHEMA,
            id: id.to_string(),
            name: format!("{id} Editor"),
            packages: Vec::new(),
            template: Some(EditorBuildProfileTemplate {
                label: label.to_string(),
                order,
            }),
        }
    }

    #[test]
    fn parses_an_optional_template_table() {
        let profile = parse_editor_build_profile(
            r#"
            schema = 1
            id = "3d"
            name = "3D Editor"
            packages = []

            [template]
            label = "Default (3D)"
            order = 0
            "#,
            "3d.toml",
        )
        .unwrap();

        let template = profile.template.expect("template table");
        assert_eq!(template.label, "Default (3D)");
        assert_eq!(template.order, 0);
    }

    #[test]
    fn profiles_without_a_template_table_parse_as_none() {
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

        assert!(profile.template.is_none());
    }

    #[test]
    fn rejects_an_empty_template_label() {
        let err = parse_editor_build_profile(
            r#"
            schema = 1
            id = "3d"
            name = "3D Editor"
            packages = []

            [template]
            label = "   "
            order = 0
            "#,
            "3d.toml",
        )
        .unwrap_err();

        assert!(matches!(
            err,
            EditorBuildProfileError::EmptyTemplateLabel { profile_id } if profile_id == "3d"
        ));
    }

    #[test]
    fn rejects_duplicate_template_order() {
        let profiles = vec![
            profile_with_template("3d", "Default (3D)", 0),
            profile_with_template("2d", "2D", 0),
        ];

        let err = template_presets_from_profiles(profiles).unwrap_err();

        assert!(matches!(
            err,
            EditorBuildProfileError::DuplicateTemplateOrder { order, first, second }
                if order == 0 && first == "3d" && second == "2d"
        ));
    }

    #[test]
    fn bundled_template_profiles_stay_platform_neutral() {
        for profile in list_bundled_editor_build_profiles().unwrap() {
            if profile.template.is_none() {
                continue;
            }
            for package in &profile.packages {
                if package == "*" {
                    continue;
                }
                let spec = catalog::package_spec(package).unwrap_or_else(|| {
                    panic!("unknown package '{package}' in profile '{}'", profile.id)
                });
                assert_ne!(
                    spec.domain,
                    EnginePackageDomain::Platform,
                    "template profile '{}' hardcodes platform package '{package}'; \
                     the host platform is appended by template_project_packages",
                    profile.id
                );
            }
        }
    }

    #[test]
    fn package_bearing_template_project_packages_append_the_host_platform_target() {
        let host = host_platform_package_id();
        let spec = catalog::package_spec(host).expect("host platform package is in the catalog");
        assert_eq!(spec.domain, EnginePackageDomain::Platform);

        for preset in bundled_template_presets().unwrap() {
            let packages = template_project_packages(&preset.id).unwrap();
            let profile_packages = resolve_bundled_editor_build_profile(&preset.id)
                .unwrap()
                .profile
                .packages;
            let mut expected = profile_packages
                .into_iter()
                .filter(|package| {
                    package != "*"
                        && catalog::package_spec(package)
                            .map_or(true, |spec| spec.domain != EnginePackageDomain::Editor)
                })
                .collect::<Vec<_>>();
            if !expected.is_empty() {
                expected.push(host.to_string());
            }
            assert_eq!(packages, expected, "template '{}'", preset.id);
        }
    }

    #[test]
    fn core_template_project_packages_stay_empty() {
        let packages = template_project_packages("core").unwrap();
        assert!(
            packages.is_empty(),
            "core project template must not seed optional runtime packages: {packages:?}"
        );
    }

    #[test]
    fn presets_are_sorted_by_order_and_exclude_profiles_without_a_template() {
        let profiles = vec![
            profile_with_template("2d", "2D", 1),
            profile_with_template("3d", "Default (3D)", 0),
            EditorBuildProfile {
                schema: EDITOR_BUILD_PROFILE_SCHEMA,
                id: "core".to_string(),
                name: "Core".to_string(),
                packages: Vec::new(),
                template: None,
            },
        ];

        let presets = template_presets_from_profiles(profiles).unwrap();
        let ids = presets
            .iter()
            .map(|preset| preset.id.as_str())
            .collect::<Vec<_>>();

        assert_eq!(ids, ["3d", "2d"]);
    }
}

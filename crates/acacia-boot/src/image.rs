use alloc::string::{String, ToString};
use alloc::vec::Vec;

use acacia_app::{SettingsEntry, SettingsScope, decode_settings_table};
use acacia_loader::{ContentImage, RuntimeManifest};

use crate::BootError;

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ScopedSettingPathError {
    #[error("invalid scoped settings path '{0}'")]
    InvalidPath(String),
    #[error("invalid runtime settings scope in '{0}'")]
    InvalidScope(String),
    #[error("project settings path '{0}' is not .acaciadata")]
    MissingExtension(String),
    #[error("project settings path '{0}' has an empty key")]
    EmptyKey(String),
}

#[derive(Debug)]
pub struct BootContent<'a> {
    pub manifest: RuntimeManifest,
    pub settings: Vec<SettingsEntry>,
    pub startup_node: Option<(String, &'a [u8])>,
}

pub fn decode_boot_content(bytes: &[u8]) -> Result<BootContent<'_>, BootError> {
    let image = ContentImage::from_bytes(bytes).map_err(BootError::Image)?;
    let manifest = image.runtime_manifest().map_err(BootError::Manifest)?;

    let mut settings = Vec::with_capacity(manifest.project_settings.len());
    for path in &manifest.project_settings {
        let (scope, key) = scoped_setting_identity(path).map_err(|error| BootError::Settings(error.to_string()))?;
        let payload = image
            .setting(path)
            .ok_or_else(|| BootError::SettingMissing(path.clone()))?;
        let table =
            decode_settings_table(payload).map_err(|error| BootError::Settings(alloc::format!("{path}: {error}")))?;
        settings.push(SettingsEntry {
            scope,
            key,
            source: path.clone(),
            table,
        });
    }

    let startup_node = manifest
        .startup_node_bin
        .as_deref()
        .map(|path| {
            image
                .node(path)
                .map(|payload| (path.to_string(), payload))
                .ok_or_else(|| BootError::StartupNodeMissing(path.to_string()))
        })
        .transpose()?;

    Ok(BootContent {
        manifest,
        settings,
        startup_node,
    })
}

pub fn scoped_setting_identity(path: &str) -> Result<(SettingsScope, String), ScopedSettingPathError> {
    if path.is_empty() || path.starts_with('/') {
        return Err(ScopedSettingPathError::InvalidPath(path.to_string()));
    }
    let mut components = path.split('/');
    let settings = components.next();
    let scope = components.next();
    let file_name = components.next();
    if settings != Some("settings")
        || components.next().is_some()
        || [settings, scope, file_name]
            .into_iter()
            .flatten()
            .any(|component| component.is_empty() || matches!(component, "." | ".."))
    {
        return Err(ScopedSettingPathError::InvalidPath(path.to_string()));
    }
    let scope = match scope {
        Some("project") => SettingsScope::Project,
        Some("player") => SettingsScope::Player,
        _ => return Err(ScopedSettingPathError::InvalidScope(path.to_string())),
    };
    let file_name = file_name.ok_or_else(|| ScopedSettingPathError::InvalidPath(path.to_string()))?;
    let key = file_name
        .strip_suffix(".acaciadata")
        .ok_or_else(|| ScopedSettingPathError::MissingExtension(path.to_string()))?;
    if key.is_empty() {
        return Err(ScopedSettingPathError::EmptyKey(path.to_string()));
    }
    Ok((scope, key.to_string()))
}

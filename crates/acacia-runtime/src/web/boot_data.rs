use crate::{RuntimeConfig, RuntimeError};

use super::fetch::{fetch_bytes, fetch_optional_bytes, fetch_text};

pub(super) async fn load_web_boot_data(
    data_base_url: &str,
    scripts_base_url: &str,
) -> Result<
    (
        RuntimeConfig,
        acacia_loader::BinaryCatalog,
        acacia_loader::PackedMemoryProvider,
        Vec<(String, toml::Table)>,
        Option<(Vec<u8>, Vec<u8>)>,
        Option<(String, Vec<u8>)>,
    ),
    RuntimeError,
> {
    let runtime_url = web_data_url(data_base_url, "runtime.toml")?;
    let config_text = fetch_text(&runtime_url).await?;
    let config: RuntimeConfig = toml::from_str(&config_text)?;

    let catalog_url = web_data_url(data_base_url, "catalog.bin")?;
    let catalog_bytes = fetch_bytes(&catalog_url).await?;
    let catalog = acacia_loader::BinaryCatalog::from_bytes(&catalog_bytes)?;

    let mut provider = acacia_loader::PackedMemoryProvider::new();
    for group in catalog_groups(&catalog)? {
        let url = web_data_url(data_base_url, &group.file)?;
        let bytes = fetch_bytes(&url).await?;
        provider.insert_group(group.file, bytes);
    }

    let mut settings = Vec::new();
    for path in &config.project_settings {
        let key = project_setting_key(path)?;
        let url = web_data_url(data_base_url, path)?;
        let text = fetch_text(&url).await?;
        let table = text.parse::<toml::Table>()?;
        settings.push((key, table));
    }

    let startup_node = match config.startup_node_bin.as_deref() {
        Some(path) => {
            let url = web_data_url(data_base_url, path)?;
            Some((path.to_string(), fetch_bytes(&url).await?))
        }
        None => None,
    };

    let field_map_url = web_data_url(scripts_base_url, "field_map.bin")?;
    let field_map = fetch_optional_bytes(&field_map_url).await?;
    let behavior_manifest_url = web_data_url(scripts_base_url, "behavior_manifest.json")?;
    let behavior_manifest = fetch_optional_bytes(&behavior_manifest_url).await?;
    let script_metadata = match (field_map, behavior_manifest) {
        (None, None) => None,
        (Some(field_map), Some(behavior_manifest)) => Some((field_map, behavior_manifest)),
        (Some(_), None) => {
            return Err(RuntimeError::Web(
                "scripts/field_map.bin exists without paired scripts/behavior_manifest.json"
                    .to_string(),
            ));
        }
        (None, Some(_)) => {
            return Err(RuntimeError::Web(
                "scripts/behavior_manifest.json exists without paired scripts/field_map.bin"
                    .to_string(),
            ));
        }
    };

    Ok((
        config,
        catalog,
        provider,
        settings,
        script_metadata,
        startup_node,
    ))
}

fn catalog_groups(
    catalog: &acacia_loader::BinaryCatalog,
) -> Result<Vec<acacia_loader::GroupDescriptor>, RuntimeError> {
    use acacia_loader::Catalog;

    let mut ids = std::collections::HashSet::new();
    let mut groups = Vec::new();
    for entry in catalog.all_entries() {
        if !ids.insert(entry.content_group) {
            continue;
        }
        let group = catalog
            .group_descriptor(entry.content_group)
            .ok_or_else(|| {
                RuntimeError::Web(format!(
                    "catalog entry {} references missing group {:?}",
                    entry.asset_id, entry.content_group
                ))
            })?;
        groups.push(group.clone());
    }
    groups.sort_by(|a, b| a.file.cmp(&b.file));
    Ok(groups)
}

fn project_setting_key(path: &str) -> Result<String, RuntimeError> {
    validate_web_data_path(path)?;
    let file_name = std::path::Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| RuntimeError::Web(format!("invalid project settings path '{path}'")))?;
    let key = file_name.strip_suffix(".acaciadata").ok_or_else(|| {
        RuntimeError::Web(format!("project settings path '{path}' is not .acaciadata"))
    })?;
    if key.is_empty() {
        return Err(RuntimeError::Web(format!(
            "project settings path '{path}' has an empty key"
        )));
    }
    Ok(key.to_string())
}

fn web_data_url(base: &str, path: &str) -> Result<String, RuntimeError> {
    validate_web_data_path(path)?;
    let trimmed = base.trim();
    if trimmed.is_empty() {
        return Err(RuntimeError::Web("web data base URL is empty".to_string()));
    }
    if trimmed.ends_with('/') {
        Ok(format!("{trimmed}{path}"))
    } else {
        Ok(format!("{trimmed}/{path}"))
    }
}

fn validate_web_data_path(path: &str) -> Result<(), RuntimeError> {
    if path.is_empty() {
        return Err(RuntimeError::Web("web data path is empty".to_string()));
    }
    let rel = std::path::Path::new(path);
    if rel.is_absolute() {
        return Err(RuntimeError::Web(format!(
            "web data path '{path}' must be relative"
        )));
    }
    for component in rel.components() {
        if !matches!(component, std::path::Component::Normal(_)) {
            return Err(RuntimeError::Web(format!(
                "web data path '{path}' must not contain traversal components"
            )));
        }
    }
    Ok(())
}

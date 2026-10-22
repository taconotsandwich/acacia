use crate::build::content_group_assets::ImportOutputIndex;
use crate::build::BuildContext;
use crate::error::BuildError;
use acacia_app::SettingsProvider;
use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_input::{config::InputConfig, InputResource, InputSettings};
use std::collections::HashSet;

pub(super) fn validate_input_assets(
    context: &BuildContext,
    outputs: &ImportOutputIndex,
    excluded: &HashSet<AssetId>,
) -> Result<(), BuildError> {
    let path = context
        .build_dir
        .join("data/settings/project/input.acaciadata");
    let selected =
        crate::build::runtime_manifest::collect_project_settings_manifest_paths(context)?;
    let mut input = if selected
        .iter()
        .any(|name| name == "settings/project/input.acaciadata")
    {
        let bytes = std::fs::read(&path)?;
        let mut table = acacia_app::settings::decode_settings_table(&bytes).map_err(|error| {
            BuildError::Other(format!("invalid project input settings: {error}"))
        })?;
        InputSettings::from_settings_table(&table).map_err(|error| {
            BuildError::Other(format!("invalid project input settings: {error}"))
        })?;
        table
            .entry("input".to_string())
            .or_insert_with(|| Value::Table(Table::new()));
        let config = InputConfig::from_value(Value::Table(table)).map_err(|error| {
            BuildError::Other(format!("invalid project input settings: {error}"))
        })?;
        InputResource::with_config(&config).map_err(|error| {
            BuildError::Other(format!("invalid project input settings: {error}"))
        })?
    } else {
        InputResource::new()
    };
    let mut assets = outputs
        .registry()
        .all_entries()
        .iter()
        .filter(|entry| {
            !excluded.contains(&entry.id())
                && entry.type_name().rsplit('.').next() == Some("InputActionMapAsset")
        })
        .collect::<Vec<_>>();
    assets.sort_by(|left, right| left.path().cmp(right.path()));
    for entry in assets {
        let Some(bytes) = outputs.read(entry.id())? else {
            continue;
        };
        let mut table = acacia_app::settings::decode_settings_table(&bytes).map_err(|error| {
            BuildError::Other(format!("invalid input asset {}: {error}", entry.path()))
        })?;
        table.remove("type");
        let config: InputConfig =
            acacia_binary::from_value(Value::Table(table)).map_err(|error| {
                BuildError::Other(format!("invalid input asset {}: {error}", entry.path()))
            })?;
        let prepared = input
            .prepare_asset_maps(&entry.id().to_string(), &config)
            .map_err(|error| {
                BuildError::Other(format!("invalid input asset {}: {error}", entry.path()))
            })?;
        input.apply_prepared_asset_maps(prepared);
    }
    Ok(())
}

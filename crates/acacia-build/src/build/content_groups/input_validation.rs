use crate::build::BuildContext;
use crate::build::content_group_assets::ImportOutputIndex;
use crate::error::{BuildError, ContentGroupBuildError};
use acacia_app::SettingsProvider;
use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_input::{INPUT_ACTION_MAP_ASSET_TYPE, InputResource, InputSettings, config::InputConfig};
use std::collections::HashSet;

/// Checks the project's input schemes and every packed input action map asset
/// against them. The schemes come from the authored settings file the build's
/// one settings selection lists, so this runs before anything is staged.
pub(super) fn validate_input_assets(
    context: &BuildContext,
    outputs: &ImportOutputIndex,
    excluded: &HashSet<AssetId>,
) -> Result<(), BuildError> {
    let selected = crate::build::runtime_manifest::project_settings_selection(context)?;
    let mut input = if selected.contains_manifest_path("settings/project/input.acaciadata") {
        let path = context.project_dir.join("settings/project/input.acaciadata");
        let text = std::fs::read_to_string(&path)?;
        let mut table = acacia_app::settings::decode_authored_settings_table(text.as_bytes())
            .map_err(ContentGroupBuildError::DecodeInputSettings)?;
        InputSettings::from_settings_table(&table).map_err(ContentGroupBuildError::LoadInputSettings)?;
        table
            .entry("input".to_string())
            .or_insert_with(|| Value::Table(Table::new()));
        let config =
            InputConfig::from_value(Value::Table(table)).map_err(ContentGroupBuildError::InputSettingsConfig)?;
        InputResource::with_config(&config).map_err(ContentGroupBuildError::InputSettingsConfig)?
    } else {
        InputResource::new()
    };
    let mut assets = outputs
        .registry()
        .all_entries()
        .iter()
        .filter(|entry| {
            !excluded.contains(&entry.id()) && entry.type_name().rsplit('.').next() == Some(INPUT_ACTION_MAP_ASSET_TYPE)
        })
        .collect::<Vec<_>>();
    assets.sort_by(|left, right| left.path().cmp(right.path()));
    for entry in assets {
        let Some(bytes) = outputs.read(entry.id())? else {
            continue;
        };
        let mut table = acacia_app::settings::decode_settings_table(&bytes).map_err(|source| {
            ContentGroupBuildError::DecodeInputAssetTable {
                path: entry.path().to_owned(),
                source,
            }
        })?;
        table.remove("type");
        let config: InputConfig = acacia_binary::from_value(Value::Table(table)).map_err(|source| {
            ContentGroupBuildError::DecodeInputAssetValue {
                path: entry.path().to_owned(),
                source,
            }
        })?;
        let prepared = input
            .prepare_asset_maps(&entry.id().to_string(), &config)
            .map_err(|source| ContentGroupBuildError::InputAssetConfig {
                path: entry.path().to_owned(),
                source,
            })?;
        input.apply_prepared_asset_maps(prepared);
    }
    Ok(())
}

use acacia_ecs::World;
use acacia_input::INPUT_ACTION_MAP_ASSET_TYPE;
use acacia_input::engine::InputState;
use acacia_input::plugin::PreparedAssetMaps;
use acacia_scripting_core::data_store::DataAssetStore;

use acacia_scripting_ffi::package_hooks::data_assets::{DataAssetPrepareError, PreparedDataAsset};

pub(crate) fn prepare(
    world: &World,
    asset_id: &str,
    type_name: &str,
    payload: &[u8],
) -> Result<Option<PreparedAssetMaps>, DataAssetPrepareError> {
    if type_name == INPUT_ACTION_MAP_ASSET_TYPE {
        let config = input_config_from_binary(payload)?;
        let prepared = match world.get_resource::<acacia_input::Input>() {
            Some(input) => InputState::of(&input).prepare_asset_maps(asset_id, &config),
            _ => InputState::new().prepare_asset_maps(asset_id, &config),
        };
        return prepared.map(Some).map_err(|error| DataAssetPrepareError::Hook {
            context: "input config build failed",
            source: Box::new(error),
        });
    }
    let was_input = world
        .get_resource::<DataAssetStore>()
        .and_then(|store| {
            store
                .get(asset_id)
                .map(|entry| entry.type_name == INPUT_ACTION_MAP_ASSET_TYPE)
        })
        .unwrap_or(false);
    if was_input && let Some(input) = world.get_resource::<acacia_input::Input>() {
        return InputState::of(&input)
            .prepare_asset_removal(asset_id)
            .map(Some)
            .map_err(|error| DataAssetPrepareError::Hook {
                context: "input asset removal failed",
                source: Box::new(error),
            });
    }
    Ok(None)
}

pub(crate) fn apply(world: &mut World, prepared: Option<PreparedAssetMaps>) {
    if let Some(prepared) = prepared {
        if world.get_resource::<acacia_input::Input>().is_none() {
            world.insert_resource(InputState::new().into_input());
        }
        InputState::of_mut(&mut world.resource_mut::<acacia_input::Input>()).apply_prepared_asset_maps(prepared);
    }
}

pub(crate) fn register() {
    struct InputAssets;
    acacia_scripting_ffi::package_hooks::data_assets::register::<InputAssets>(|world, asset_id, type_name, payload| {
        Ok(prepare(world, asset_id, type_name, payload)?
            .map(|prepared| PreparedDataAsset::new(move |world| apply(world, Some(prepared)))))
    });
}
/// Decode a binary `AVAL` input payload into an [`acacia_input::config::InputConfig`], dropping the root
/// `type` envelope field before deserializing the remaining table.
pub(crate) fn input_config_from_binary(
    bytes: &[u8],
) -> Result<acacia_input::config::InputConfig, DataAssetPrepareError> {
    let mut table = acacia_scripting_ffi::ffi::data_asset::envelope::decode_binary_table(bytes)?;
    table.remove("type");
    acacia_binary::from_value(acacia_binary::Value::Table(table)).map_err(|error| DataAssetPrepareError::Hook {
        context: "input config parse failed",
        source: Box::new(error),
    })
}

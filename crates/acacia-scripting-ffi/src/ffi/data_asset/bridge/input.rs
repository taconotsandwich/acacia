use acacia_ecs::World;
use acacia_input::plugin::PreparedAssetMaps;
use acacia_input::InputResource;
use acacia_scripting_core::data_store::DataAssetStore;

use super::INPUT_ACTION_MAP_ASSET_TYPE;

pub(super) fn prepare(
    world: &World,
    asset_id: &str,
    type_name: &str,
    payload: &[u8],
) -> Result<Option<PreparedAssetMaps>, String> {
    if type_name == INPUT_ACTION_MAP_ASSET_TYPE {
        let config = super::super::input_config_from_binary(payload)?;
        let prepared = if let Some(input) = world.get_resource::<InputResource>() {
            input.prepare_asset_maps(asset_id, &config)
        } else {
            InputResource::new().prepare_asset_maps(asset_id, &config)
        };
        return prepared
            .map(Some)
            .map_err(|error| format!("input config build failed: {error}"));
    }
    let was_input = world
        .get_resource::<DataAssetStore>()
        .and_then(|store| {
            store
                .get(asset_id)
                .map(|entry| entry.type_name == INPUT_ACTION_MAP_ASSET_TYPE)
        })
        .unwrap_or(false);
    if was_input {
        if let Some(input) = world.get_resource::<InputResource>() {
            return input
                .prepare_asset_removal(asset_id)
                .map(Some)
                .map_err(|error| format!("input asset removal failed: {error}"));
        }
    }
    Ok(None)
}

pub(super) fn apply(world: &mut World, prepared: Option<PreparedAssetMaps>) {
    if let Some(prepared) = prepared {
        if world.get_resource::<InputResource>().is_none() {
            world.insert_resource(InputResource::new());
        }
        world
            .resource_mut::<InputResource>()
            .apply_prepared_asset_maps(prepared);
    }
}

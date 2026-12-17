use acacia_binary::Value;
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_node::NodeFile;

#[cfg(feature = "scripting")]
mod managed;

/// The asset references a scene's scripts hold, for scene readiness to load
/// before the scene activates.
///
/// Data assets are left out: their one owner is the data store, which reads
/// their raw bytes at boot, and the asset server registers no loader for them.
/// A scene never waits on a data asset. A reference the catalog does not know,
/// or whose type is no registered data type, stays in, so readiness still
/// reports it.
pub(crate) fn collect(
    world: &World,
    scene: &NodeFile,
    registry: &acacia_node::NodeComponentRegistry,
    _loaded: &[AssetId],
) -> Vec<String> {
    let mut references = Vec::new();
    #[cfg(feature = "scripting")]
    managed::collect(world, scene, registry, &mut references);
    #[cfg(not(feature = "scripting"))]
    let _ = registry;
    #[cfg(all(not(target_arch = "wasm32"), feature = "scripting-rs"))]
    if let Some(registry) = crate::rust_scripts::native_script_registry_for_world(world) {
        for node in &scene.nodes {
            for (name, table) in &node.scripts {
                let Some(entry) = registry.iter().find(|entry| entry.name().as_str() == name) else {
                    continue;
                };
                let Some(table) = table.as_table() else {
                    continue;
                };
                for field in entry
                    .fields()
                    .iter()
                    .filter(|field| field.kind == acacia_script_manifest::FieldKind::AssetRef)
                {
                    let stored = std::iter::once(field.name.as_str())
                        .chain(field.former_names.iter().copied())
                        .find_map(|key| table.get(key));
                    if let Some(value) = stored {
                        reference_value(value, &mut references);
                    } else if let Some(default) = &field.default {
                        reference_value(default, &mut references);
                    }
                }
            }
        }
    }
    references.retain(|reference| !is_data_asset(world, reference));
    references
}

/// Whether `reference` names an asset whose catalog type is a registered data
/// type: a managed one in the [`DataAssetStore`], the rule the boot data
/// pre-cache applies, or a native one by its asset header.
///
/// [`DataAssetStore`]: acacia_scripting_core::data_store::DataAssetStore
fn is_data_asset(world: &World, reference: &str) -> bool {
    let Some(type_name) = reference
        .parse::<AssetId>()
        .ok()
        .and_then(|id| world.get_resource::<acacia_loader::AssetServer>()?.type_name_for_id(id))
    else {
        return false;
    };
    #[cfg(feature = "scripting")]
    if world
        .get_resource::<acacia_scripting_core::data_store::DataAssetStore>()
        .is_some_and(|store| store.registered_type_id(&type_name).is_some())
    {
        return true;
    }
    #[cfg(all(not(target_arch = "wasm32"), feature = "scripting-rs"))]
    if crate::rust_scripts::native_data_registry_for_world(world)
        .is_some_and(|registry| registry.iter().any(|entry| entry.header() == type_name))
    {
        return true;
    }
    false
}

fn reference_value(value: &Value, references: &mut Vec<String>) {
    match value {
        Value::String(text) if text.parse::<AssetId>().is_ok_and(|id| id != AssetId::NIL) => {
            references.push(text.clone())
        }
        Value::Array(values) => {
            for value in values {
                reference_value(value, references);
            }
        }
        _ => {}
    }
}

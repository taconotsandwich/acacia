use acacia_binary::Value;
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_node::NodeFile;

#[cfg(feature = "scripting")]
mod managed;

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
                let Some(entry) = registry.iter().find(|entry| entry.name().as_str() == name)
                else {
                    continue;
                };
                let Some(table) = table.as_table() else {
                    continue;
                };
                for field in entry
                    .fields()
                    .iter()
                    .filter(|field| field.kind == acacia_script_rs::FieldKind::AssetRef)
                {
                    if let Some(value) = table.get(&field.name) {
                        reference_value(value, &mut references);
                    } else if let Some(default) = &field.default {
                        let values =
                            acacia_scripting_core::field_tlv::authored_fields_to_value_table(vec![
                                (field.name.clone(), default.clone()),
                            ]);
                        if let Some(value) = values.get(&field.name) {
                            reference_value(value, &mut references);
                        }
                    }
                }
            }
        }
    }
    references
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

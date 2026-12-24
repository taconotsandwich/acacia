//! What a script's required component and a component added by its kind come
//! from: the empty field table, decoded by the registration the component's
//! name leads to.

use acacia_api_desc::default_descriptor_key_for_component;
use acacia_binary::{Table, Value};
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry};

use super::super::engine_app;

/// An empty table adds what the declared default table adds. A component with
/// fields declares its default, so that the editor adds that same component.
#[test]
fn every_component_decodes_an_empty_table_to_its_default() {
    let mut app = engine_app();
    let registry = app.world.remove_resource::<NodeComponentRegistry>().unwrap();

    let mut broken: Vec<String> = registry
        .descriptors()
        .filter_map(|descriptor| {
            let fault = difference_from_default(&mut app, descriptor).err()?;
            Some(format!("{}: {fault}", descriptor.name))
        })
        .collect();

    broken.sort();
    assert!(
        broken.is_empty(),
        "components that cannot be added at their defaults:\n{}",
        broken.join("\n")
    );
}

fn difference_from_default(app: &mut acacia_app::App, descriptor: &NodeComponentDescriptor) -> Result<(), String> {
    let mut saved_after_decoding = |table: &Value| {
        let entity = app.world.spawn();
        (descriptor.deserialize_fn)(&mut app.world, entity, table).map_err(|error| error.to_string())?;
        let serialize = descriptor.serialize_fn.as_ref().ok_or("it cannot be saved")?;
        serialize(&app.world, entity)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "decoding adds nothing".to_string())
    };

    let added = saved_after_decoding(&Value::Table(Table::new()))?;
    let Some(default_fn) = descriptor.default_fn.as_ref() else {
        return if descriptor.component_descriptor.fields.is_empty() {
            Ok(())
        } else {
            Err("it has fields and declares no default".to_string())
        };
    };
    let default = saved_after_decoding(&default_fn().map_err(|error| error.to_string())?)?;
    if added == default {
        Ok(())
    } else {
        Err(format!("an empty table adds {added:?}, its default is {default:?}"))
    }
}

/// A Rust script names a required component by its ECS name and a C# script by
/// its class name. Both reach the registration through the key table alone.
#[test]
fn every_component_name_leads_to_its_descriptor_key() {
    let app = engine_app();
    let registry = app.world.resource::<NodeComponentRegistry>();

    let mut wrong = Vec::new();
    for descriptor in registry.descriptors() {
        let ecs_name = app.world.component_registry().get(descriptor.type_id).unwrap().name;
        for name in [descriptor.name, ecs_name] {
            let key = default_descriptor_key_for_component(name);
            if key != descriptor.descriptor.key {
                wrong.push(format!("{name} leads to {key}, not {}", descriptor.descriptor.key));
            }
        }
    }

    wrong.sort();
    wrong.dedup();
    assert!(
        wrong.is_empty(),
        "component names without their descriptor key:\n{}",
        wrong.join("\n")
    );
}

use acacia_editor::play::PlayError;
use acacia_scripting::field_map::{dynamic_toml_to_binary, FieldMapResource};
use acacia_scripting_core::{DynamicFieldValue, DynamicScriptFields, ScriptTypeId, ScriptTypeMap};

use super::session::PlaySession;

pub(super) fn send(
    session: &mut PlaySession,
    script: &str,
    field: &str,
    value: &str,
) -> Result<(), PlayError> {
    if session.scripting.is_none() {
        return Err(PlayError::backend(
            "no managed scripts are running in this play session",
        ));
    }

    let entities = session.entities.clone();
    let world = &mut session.app.world;

    let (type_id, entry) = {
        let field_map = world.get_resource::<FieldMapResource>().ok_or_else(|| {
            PlayError::backend("script field map is not loaded; was the project built?")
        })?;
        let blob = field_map
            .get_by_name(script)
            .ok_or_else(|| PlayError::backend(format!("unknown script type '{script}'")))?;
        let entry = blob
            .dynamic_fields
            .iter()
            .find(|dynamic| dynamic.name == field)
            .cloned()
            .ok_or_else(|| {
                PlayError::backend(format!(
                    "script '{script}' has no string field '{field}' to receive a command"
                ))
            })?;
        (blob.type_id, entry)
    };

    let bytes = dynamic_toml_to_binary(&toml::Value::String(value.to_owned()), &entry)
        .ok_or_else(|| PlayError::backend("failed to encode command value"))?;

    let component_id = world
        .get_resource::<ScriptTypeMap>()
        .and_then(|map| map.component_id(ScriptTypeId(type_id)))
        .ok_or_else(|| PlayError::backend("script type is not registered in the world"))?;
    let target = entities
        .into_iter()
        .find(|&entity| world.has_component_by_id(entity, component_id))
        .ok_or_else(|| {
            PlayError::backend(format!("no live entity is running script '{script}'"))
        })?;

    if world.get_component::<DynamicScriptFields>(target).is_none() {
        world.add_component(target, DynamicScriptFields::default());
    }
    world
        .get_component_mut::<DynamicScriptFields>(target)
        .expect("DynamicScriptFields present after ensure")
        .set(type_id, field.to_owned(), DynamicFieldValue::binary(bytes));

    Ok(())
}

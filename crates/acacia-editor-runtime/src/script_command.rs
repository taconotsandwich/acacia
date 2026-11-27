use acacia_editor_play::PlayError;
use acacia_script_fields::field_map::{FieldMapResource, dynamic_value_to_binary};
use {
    acacia_script_fields::DynamicFieldValue,
    acacia_scripting_core::{ManagedScriptStore, ScriptTypeId},
};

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

    let bytes = dynamic_value_to_binary(&acacia_binary::Value::String(value.to_owned()), &entry)
        .ok_or_else(|| PlayError::backend("failed to encode command value"))?;

    let script_type_id = ScriptTypeId(type_id);
    let target = {
        let store = world
            .get_resource::<ManagedScriptStore>()
            .ok_or_else(|| PlayError::backend("managed script storage is not registered"))?;
        entities
            .into_iter()
            .find(|&entity| store.contains(entity, script_type_id))
            .ok_or_else(|| {
                PlayError::backend(format!("no live entity is running script '{script}'"))
            })?
    };

    world
        .resource_mut::<ManagedScriptStore>()
        .dynamic_fields_mut(target)
        .expect("managed script storage present after target lookup")
        .set(type_id, field.to_owned(), DynamicFieldValue::binary(bytes));

    Ok(())
}

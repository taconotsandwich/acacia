use acacia_core::Entity;
use acacia_ecs::World;
#[cfg(feature = "native-script-replication")]
use acacia_script_rs::replication::{
    capture_script_fields, prepare_script_fields, NativeScriptFieldSnapshot,
};
use acacia_scripting_core::DynamicScriptFields;
#[cfg(feature = "native-script-replication")]
use acacia_scripting_core::ScriptTypeId;

#[cfg(feature = "native-script-replication")]
use super::super::script::NativeScriptReplication;
use super::plan::ScriptStorageValue;
use super::schema::ScriptMetadata;
use super::EcsIrClientApplyError;

#[cfg(feature = "native-script-replication")]
pub(super) fn capture(
    world: &World,
    entity: Entity,
    script: &ScriptMetadata,
) -> Result<NativeScriptFieldSnapshot, EcsIrClientApplyError> {
    let native = world
        .get_resource::<NativeScriptReplication>()
        .ok_or(EcsIrClientApplyError::MissingScriptTypes)?;
    let entry = native
        .registry
        .get(ScriptTypeId(script.field_map.type_id))
        .ok_or(EcsIrClientApplyError::MissingScriptMetadata {
            script_type_id: script.field_map.type_id,
        })?;
    capture_script_fields(world, entity, entry, &script.field_map)
        .map_err(EcsIrClientApplyError::NativeStorage)
}

pub(super) fn prepare(
    world: &World,
    entity: Option<Entity>,
    script: &ScriptMetadata,
    fixed: Vec<u8>,
    dynamic: &DynamicScriptFields,
) -> Result<ScriptStorageValue, EcsIrClientApplyError> {
    #[cfg(not(feature = "native-script-replication"))]
    let _ = (world, entity, dynamic);
    #[cfg(feature = "native-script-replication")]
    if let Some(component) = script.native_component {
        let native = world
            .get_resource::<NativeScriptReplication>()
            .ok_or(EcsIrClientApplyError::MissingScriptTypes)?;
        let script_type_id = script.field_map.type_id;
        let entry = native
            .registry
            .get(ScriptTypeId(script_type_id))
            .ok_or(EcsIrClientApplyError::MissingScriptMetadata { script_type_id })?;
        let mut fields = DynamicScriptFields::default();
        for (name, value) in dynamic.iter_script(script_type_id) {
            fields.set(script_type_id, name.to_owned(), value.clone());
        }
        let instance = prepare_script_fields(
            world,
            entity,
            entry,
            &script.field_map,
            &NativeScriptFieldSnapshot {
                fixed,
                dynamic: fields,
            },
        )
        .map_err(EcsIrClientApplyError::NativeStorage)?;
        return Ok(ScriptStorageValue::Native {
            component,
            instance,
        });
    }
    Ok(ScriptStorageValue::Managed {
        fixed_fields: fixed,
        callback_mask: script.callback_mask,
    })
}

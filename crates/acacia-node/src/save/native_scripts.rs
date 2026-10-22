use acacia_binary::{Table, Value};
use acacia_scripting_core::field_tlv::authored_fields_to_value_table;
use acacia_scripting_core::native_script_fields::NativeScriptFieldReaders;

use super::writer::{Entity, NodeError, Uuid, World};

#[expect(
    clippy::disallowed_methods,
    reason = "a snapshot records each native script's local enable bit"
)]
pub(super) fn collect_native_script_tables(
    world: &World,
    entity: Entity,
    node: Uuid,
    scripts: &mut Table,
) -> Result<(), NodeError> {
    let Some(readers) = world.get_resource::<NativeScriptFieldReaders>() else {
        return Ok(());
    };
    for (component, reader) in &readers.0 {
        if !world.has_component_by_id(entity, *component) {
            continue;
        }
        let error = |message| NodeError::ScriptStorage {
            node,
            script: reader.name.clone(),
            message,
        };
        let captured = (reader.capture)(world, entity, *component).map_err(error)?;
        let count = captured.len();
        let mut fields = authored_fields_to_value_table(captured);
        if fields.len() != count {
            return Err(error(
                "native field capture contains duplicate names".into(),
            ));
        }
        let enabled = !world.component_is_enableable(*component)
            || world.is_instance_enabled_by_id(entity, *component, 0);
        crate::set_component_table_enabled(&mut fields, enabled);
        if scripts
            .insert(reader.name.clone(), Value::Table(fields))
            .is_some()
        {
            return Err(error(
                "multiple live stores resolve to the same canonical script name".into(),
            ));
        }
    }
    Ok(())
}

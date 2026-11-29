use super::super::super::entity::NetworkEntityId;
use super::super::EcsIrClientApplyError;
use super::super::plan::ScriptOwnership;
use super::super::schema::{MetadataSnapshot, ScriptMetadata};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_script_fields::field_map::{
    DynamicFieldDefault, FIELD_TAG_REFERENCE_RID, FieldBlobEntry,
};
use acacia_script_fields::reference_table::{CollectedReference, ReferencePayload};
use acacia_scripting_core::script_packet::RetirementIdentity;
use std::collections::{BTreeMap, BTreeSet};
use {
    acacia_script_fields::{
        DynamicFieldValue, DynamicScriptFields, PendingScriptFieldOrigin, PendingScriptFields,
    },
    acacia_scripting_core::{ManagedScriptStore, ScriptTypeId},
};

pub(super) fn collect_present_scripts(
    world: &World,
    metadata: &MetadataSnapshot,
    existing: Option<Entity>,
    current_ownership: &ScriptOwnership,
) -> Result<BTreeSet<u64>, EcsIrClientApplyError> {
    let mut present_scripts = BTreeSet::new();
    if let Some(entity) = existing {
        for (script_type_id, script) in &metadata.scripts {
            if script_present(world, entity, script) {
                present_scripts.insert(*script_type_id);
            }
        }
    }
    for script_type_id in current_ownership.all() {
        if !present_scripts.contains(&script_type_id) {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "owned script storage disappeared before ECS IR mutation",
            ));
        }
    }
    Ok(present_scripts)
}

fn script_present(world: &World, entity: Entity, script: &ScriptMetadata) -> bool {
    if let Some(component) = script.native_component {
        return world.component_added_at(entity, component).is_some();
    }
    world
        .get_resource::<ManagedScriptStore>()
        .is_some_and(|store| store.contains(entity, ScriptTypeId(script.field_map.type_id)))
        || world
            .get_component::<PendingScriptFields>(entity)
            .and_then(|pending| pending_origin(&pending, &script.type_name))
            == Some(PendingScriptFieldOrigin::ExistingNativeStorage)
}

pub(super) fn pending_origin(
    pending: &PendingScriptFields,
    type_name: &str,
) -> Option<PendingScriptFieldOrigin> {
    pending.origin(type_name).or_else(|| {
        let simple = type_name.rsplit('.').next()?;
        (simple != type_name)
            .then(|| pending.origin(simple))
            .flatten()
    })
}

pub(super) fn remove_pending_script(pending: &mut PendingScriptFields, type_name: &str) {
    pending.remove(type_name);
    if let Some(simple) = type_name.rsplit('.').next()
        && simple != type_name
    {
        pending.remove(simple);
    }
}

pub(super) fn read_fixed_blob(
    world: &World,
    entity: Option<Entity>,
    network_id: NetworkEntityId,
    script_type_id: u64,
    info: &ScriptMetadata,
) -> Result<Vec<u8>, EcsIrClientApplyError> {
    if info.blob_size == 0 {
        return Ok(Vec::new());
    }
    let entity = entity.ok_or(EcsIrClientApplyError::MissingFixedStorage {
        entity: network_id,
        script_type_id,
    })?;
    let bytes = {
        let store = world.get_resource::<ManagedScriptStore>().ok_or(
            EcsIrClientApplyError::MissingFixedStorage {
                entity: network_id,
                script_type_id,
            },
        )?;
        let entry = store.get(entity, ScriptTypeId(script_type_id)).ok_or(
            EcsIrClientApplyError::MissingFixedStorage {
                entity: network_id,
                script_type_id,
            },
        )?;
        entry.fixed_fields().to_vec()
    };
    if bytes.len() != info.blob_size {
        return Err(EcsIrClientApplyError::FixedStorageMetadata { script_type_id });
    }
    Ok(bytes)
}

pub(super) fn seed_dynamic_defaults(
    dynamic: &mut DynamicScriptFields,
    script_type_id: u64,
    entry: &FieldBlobEntry,
) -> Result<(), EcsIrClientApplyError> {
    for field in &entry.dynamic_fields {
        if dynamic.get(script_type_id, &field.name).is_some() {
            continue;
        }
        let bytes = dynamic_default(&entry.dynamic_defaults, &field.name).ok_or_else(|| {
            EcsIrClientApplyError::MissingDynamicDefault {
                script_type_id,
                field_name: field.name.clone(),
            }
        })?;
        dynamic.set(
            script_type_id,
            field.name.clone(),
            DynamicFieldValue::binary(bytes.to_vec()),
        );
    }
    Ok(())
}

fn dynamic_default<'a>(defaults: &'a [DynamicFieldDefault], name: &str) -> Option<&'a [u8]> {
    defaults
        .iter()
        .find(|default| default.name == name)
        .map(|default| default.bytes.as_slice())
}

pub(super) fn script_has_references(entry: &FieldBlobEntry) -> bool {
    entry
        .fields
        .iter()
        .any(|field| field.type_tag == FIELD_TAG_REFERENCE_RID)
        || entry
            .dynamic_fields
            .iter()
            .any(|field| field.contains_reference_rid())
}

pub(super) fn complete_reference_payload(
    script_type_id: u64,
    info: &ScriptMetadata,
    fixed: Vec<u8>,
    dynamic: &DynamicScriptFields,
) -> Result<ReferencePayload, EcsIrClientApplyError> {
    let mut values = BTreeMap::new();
    for field in &info.field_map.dynamic_fields {
        let bytes = dynamic
            .get(script_type_id, &field.name)
            .map(|value| value.bytes.clone())
            .or_else(|| {
                dynamic_default(&info.field_map.dynamic_defaults, &field.name).map(<[u8]>::to_vec)
            })
            .ok_or_else(|| EcsIrClientApplyError::MissingDynamicDefault {
                script_type_id,
                field_name: field.name.clone(),
            })?;
        values.insert(field.name.clone(), bytes);
    }
    Ok(ReferencePayload::new(fixed, values))
}

pub(super) fn retirement_identities(
    owner: u64,
    collected: &[CollectedReference],
) -> Vec<RetirementIdentity> {
    collected
        .iter()
        .filter(|collected| collected.entry().gc_handle().0 != 0)
        .map(|collected| RetirementIdentity {
            table_owner_id: owner,
            reference_id: collected.id().get(),
            concrete_type_id: collected.entry().concrete_type_id(),
            layout_id: collected.entry().layout_id().get(),
            gc_handle: collected.entry().gc_handle().0,
            reason: 0,
        })
        .collect()
}

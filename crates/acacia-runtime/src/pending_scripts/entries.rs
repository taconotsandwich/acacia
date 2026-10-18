use super::ordering::{order_pending_script_entries, PendingScriptOrderingFailure};
use super::requirements::PendingRequirementFailure;
use super::ManagedScriptAttachReport;
use acacia_ecs::IncludeInactive;

#[derive(Debug)]
pub(super) struct PendingManagedScriptEntry {
    pub(super) entity_bits: u64,
    pub(super) script_name: String,
    pub(super) field_payload: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct PendingScriptRecordKey {
    pub(super) entity_bits: u64,
    pub(super) script_name: String,
}

/// Every pending script except those in `excluded`, ordered so what a script
/// requires attaches before it.
pub(super) fn collect_pending_managed_script_entries(
    world: &acacia_ecs::World,
    excluded: &[PendingRequirementFailure],
) -> (
    Vec<PendingManagedScriptEntry>,
    Vec<PendingScriptOrderingFailure>,
) {
    let mut entries = Vec::new();
    world.for_each_component::<acacia_scripting_core::PendingScriptFields>(
        IncludeInactive,
        |entity, pending| {
            let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
            for (script_name, field_payload) in &pending.scripts {
                if excluded.iter().any(|failure| {
                    failure.entity_bits == entity_bits && failure.script_name == *script_name
                }) {
                    continue;
                }
                entries.push(PendingManagedScriptEntry {
                    entity_bits,
                    script_name: script_name.clone(),
                    field_payload: field_payload.clone(),
                });
            }
        },
    );

    entries.sort_by(|a, b| {
        a.entity_bits
            .cmp(&b.entity_bits)
            .then_with(|| a.script_name.cmp(&b.script_name))
    });
    let requirements = world
        .get_resource::<acacia_scripting_core::ScriptTypeMap>()
        .map(|types| {
            types
                .iter_script_types()
                .map(|type_id| {
                    (
                        type_id.0,
                        types
                            .required_components(*type_id)
                            .iter()
                            .map(|required| required.0)
                            .collect::<Vec<_>>(),
                    )
                })
                .collect::<std::collections::BTreeMap<_, _>>()
        })
        .unwrap_or_default();
    let ordering = order_pending_script_entries(entries, &requirements);
    for failure in &ordering.failures {
        tracing::warn!(
            "rejecting managed scripts [{}] on entity {:#x}: required-script graph contains a cycle or depends on one among [{}]",
            failure
                .entries
                .iter()
                .map(|entry| entry.script_name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            failure.entity_bits,
            failure.blocked_names.join(", ")
        );
    }
    (ordering.entries, ordering.failures)
}

pub(super) fn consume_pending_script_records(
    world: &mut acacia_ecs::World,
    records: &[PendingScriptRecordKey],
) -> Vec<acacia_core::Entity> {
    let mut grouped = std::collections::BTreeMap::<u64, Vec<&str>>::new();
    for record in records {
        grouped
            .entry(record.entity_bits)
            .or_default()
            .push(&record.script_name);
    }

    let mut finalized = Vec::new();
    for (entity_bits, names) in grouped {
        let entity = acacia_core::Entity::from(acacia_scripting_core::FfiEntity(entity_bits));
        if !world.is_alive(entity) {
            continue;
        }
        let remove_component = world
            .get_component_mut::<acacia_scripting_core::PendingScriptFields>(entity)
            .is_some_and(|pending| {
                for name in names {
                    pending.remove(name);
                }
                pending.is_empty()
            });
        if remove_component
            && world.remove_component::<acacia_scripting_core::PendingScriptFields>(entity)
        {
            finalized.push(entity);
        }
    }
    finalized
}

pub(super) fn collect_finalized_script_references(
    world: &mut acacia_ecs::World,
    entities: Vec<acacia_core::Entity>,
    report: &mut ManagedScriptAttachReport,
) {
    for entity in entities {
        if let Err(error) =
            acacia_script_cs::ffi::script::collect_deferred_script_references_from_world(
                world, entity,
            )
        {
            let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
            report.failed += 1;
            report.failed_details.push(format!(
                "deferred reference collection on entity {entity_bits:#x}: {error}"
            ));
        }
    }
}

pub(super) fn encode_pending_managed_script_entries(
    entries: &[PendingManagedScriptEntry],
) -> Vec<u8> {
    let mut buffer = Vec::new();
    for entry in entries {
        let name_bytes = entry.script_name.as_bytes();
        if name_bytes.len() > u16::MAX as usize {
            tracing::warn!(
                "skipping managed script with overlong type name: {}",
                entry.script_name
            );
            continue;
        }
        if entry.field_payload.len() > u32::MAX as usize {
            tracing::warn!(
                "skipping managed script {} because field data is too large",
                entry.script_name
            );
            continue;
        }

        buffer.extend_from_slice(&entry.entity_bits.to_le_bytes());
        buffer.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        buffer.extend_from_slice(name_bytes);
        buffer.extend_from_slice(&(entry.field_payload.len() as u32).to_le_bytes());
        buffer.extend_from_slice(&entry.field_payload);
    }
    buffer
}

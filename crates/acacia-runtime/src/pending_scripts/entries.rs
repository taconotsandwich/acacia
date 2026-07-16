use super::ManagedScriptAttachReport;
use super::ordering::{order_pending_script_entries, PendingScriptOrderingFailure};

#[derive(Debug)]
pub(super) struct PendingManagedScriptEntry {
    pub(super) entity_bits: u64,
    pub(super) script_name: String,
    pub(super) field_toml: Vec<u8>,
}

#[derive(Debug)]
pub(super) struct PendingScriptNameCollision {
    pub(super) entity_bits: u64,
    pub(super) canonical_name: String,
    pub(super) authored_names: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct PendingScriptRecordKey {
    pub(super) entity_bits: u64,
    pub(super) script_name: String,
}

pub(super) fn canonicalize_pending_script_names(
    world: &mut acacia_ecs::World,
) -> Vec<PendingScriptNameCollision> {
    let component_id =
        acacia_core::ComponentTypeId::of::<acacia_scripting_core::PendingScriptFields>();
    let updates = {
        let Some(field_map) =
            world.get_resource::<acacia_scripting_core::field_map::FieldMapResource>()
        else {
            return Vec::new();
        };
        world
            .iter_component_by_id(component_id)
            .map(|(entity, ptr)| {
                let pending =
                    unsafe { &*(ptr as *const acacia_scripting_core::PendingScriptFields) };
                let entity_bits = (entity.generation() as u64) << 32 | u64::from(entity.index());
                let (normalized, collisions) =
                    canonicalize_pending_script_component(pending, field_map, entity_bits);
                (entity, normalized, collisions)
            })
            .collect::<Vec<_>>()
    };

    let mut collisions = Vec::new();
    for (entity, normalized, entity_collisions) in updates {
        if let Some(pending) =
            world.get_component_mut::<acacia_scripting_core::PendingScriptFields>(entity)
        {
            *pending = normalized;
        }
        collisions.extend(entity_collisions);
    }
    collisions.sort_unstable_by(|left, right| {
        left.entity_bits
            .cmp(&right.entity_bits)
            .then_with(|| left.canonical_name.cmp(&right.canonical_name))
    });
    for collision in &collisions {
        tracing::warn!(
            "rejecting managed scripts [{}] on entity {:#x}: all resolve to canonical name {}",
            collision.authored_names.join(", "),
            collision.entity_bits,
            collision.canonical_name
        );
    }
    collisions
}

pub(super) fn canonicalize_pending_script_component(
    pending: &acacia_scripting_core::PendingScriptFields,
    field_map: &acacia_scripting_core::field_map::FieldMapResource,
    entity_bits: u64,
) -> (
    acacia_scripting_core::PendingScriptFields,
    Vec<PendingScriptNameCollision>,
) {
    let mut grouped = std::collections::BTreeMap::<
        String,
        Vec<(
            String,
            Vec<u8>,
            acacia_scripting_core::PendingScriptFieldOrigin,
            bool,
        )>,
    >::new();
    for (authored_name, bytes) in &pending.scripts {
        let canonical_name = field_map
            .canonical_name_for_authored(authored_name)
            .unwrap_or(authored_name)
            .to_owned();
        let origin = pending
            .origin(authored_name)
            .unwrap_or(acacia_scripting_core::PendingScriptFieldOrigin::AuthoredToml);
        let enabled = pending.is_enabled(authored_name).unwrap_or(true);
        grouped.entry(canonical_name).or_default().push((
            authored_name.clone(),
            bytes.clone(),
            origin,
            enabled,
        ));
    }

    let mut normalized = acacia_scripting_core::PendingScriptFields::default();
    let mut collisions = Vec::new();
    for (canonical_name, mut scripts) in grouped {
        scripts.sort_unstable_by(|left, right| left.0.cmp(&right.0));
        if scripts.len() > 1 {
            let authored_names = scripts
                .iter()
                .map(|(name, _, _, _)| name.clone())
                .collect::<Vec<_>>();
            for (authored_name, bytes, origin, enabled) in scripts {
                match origin {
                    acacia_scripting_core::PendingScriptFieldOrigin::AuthoredToml => {
                        normalized.insert_authored_with_enabled(authored_name, bytes, enabled);
                    }
                    acacia_scripting_core::PendingScriptFieldOrigin::MaterializedBlob => {
                        normalized.insert_materialized_with_enabled(authored_name, bytes, enabled);
                    }
                    acacia_scripting_core::PendingScriptFieldOrigin::ExistingNativeStorage => {
                        normalized.insert_existing_native(authored_name.clone());
                        normalized.set_enabled(&authored_name, enabled);
                    }
                }
            }
            collisions.push(PendingScriptNameCollision {
                entity_bits,
                canonical_name,
                authored_names,
            });
            continue;
        }
        let (authored_name, bytes, origin, enabled) = scripts.pop().unwrap();
        debug_assert_eq!(
            field_map
                .canonical_name_for_authored(&authored_name)
                .unwrap_or(&authored_name),
            canonical_name
        );
        match origin {
            acacia_scripting_core::PendingScriptFieldOrigin::AuthoredToml => {
                normalized.insert_authored_with_enabled(canonical_name, bytes, enabled);
            }
            acacia_scripting_core::PendingScriptFieldOrigin::MaterializedBlob => {
                normalized.insert_materialized_with_enabled(canonical_name, bytes, enabled);
            }
            acacia_scripting_core::PendingScriptFieldOrigin::ExistingNativeStorage => {
                normalized.insert_existing_native(canonical_name.clone());
                normalized.set_enabled(&canonical_name, enabled);
            }
        }
    }
    (normalized, collisions)
}

pub(super) fn collect_pending_managed_script_entries(
    world: &acacia_ecs::World,
    collisions: &[PendingScriptNameCollision],
) -> (
    Vec<PendingManagedScriptEntry>,
    Vec<PendingScriptRecordKey>,
    Vec<PendingScriptOrderingFailure>,
) {
    let type_id = acacia_core::ComponentTypeId::of::<acacia_scripting_core::PendingScriptFields>();
    let mut entries = Vec::new();
    let mut skipped = Vec::new();
    let collision_keys = collisions
        .iter()
        .flat_map(|collision| {
            collision
                .authored_names
                .iter()
                .map(|name| (collision.entity_bits, name.as_str()))
        })
        .collect::<std::collections::BTreeSet<_>>();

    for (entity, ptr) in world.iter_component_by_id(type_id) {
        let pending = unsafe { &*(ptr as *const acacia_scripting_core::PendingScriptFields) };
        let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
        for (script_name, field_toml) in &pending.scripts {
            if collision_keys.contains(&(entity_bits, script_name.as_str())) {
                continue;
            }
            let Some(field_toml) = normalized_pending_script_toml(script_name, field_toml) else {
                skipped.push(PendingScriptRecordKey {
                    entity_bits,
                    script_name: script_name.clone(),
                });
                continue;
            };
            entries.push(PendingManagedScriptEntry {
                entity_bits,
                script_name: script_name.clone(),
                field_toml,
            });
        }
    }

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
    skipped.sort_unstable_by(|left, right| {
        left.entity_bits
            .cmp(&right.entity_bits)
            .then_with(|| left.script_name.cmp(&right.script_name))
    });
    (ordering.entries, skipped, ordering.failures)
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
            acacia_scripting::ffi::script::collect_deferred_script_references_from_world(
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
        if entry.field_toml.len() > u32::MAX as usize {
            tracing::warn!(
                "skipping managed script {} because field data is too large",
                entry.script_name
            );
            continue;
        }

        buffer.extend_from_slice(&entry.entity_bits.to_le_bytes());
        buffer.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        buffer.extend_from_slice(name_bytes);
        buffer.extend_from_slice(&(entry.field_toml.len() as u32).to_le_bytes());
        buffer.extend_from_slice(&entry.field_toml);
    }
    buffer
}

fn normalized_pending_script_toml(script_name: &str, field_toml: &[u8]) -> Option<Vec<u8>> {
    let Ok(toml_text) = std::str::from_utf8(field_toml) else {
        return Some(field_toml.to_vec());
    };
    let Ok(mut fields) = toml_text.parse::<toml::Table>() else {
        return Some(field_toml.to_vec());
    };
    fields.remove(acacia_node::SCRIPT_METADATA_TABLE);
    match toml::to_string(&fields) {
        Ok(text) => Some(text.into_bytes()),
        Err(err) => {
            tracing::warn!("failed to normalize script fields for {script_name}: {err}");
            Some(field_toml.to_vec())
        }
    }
}

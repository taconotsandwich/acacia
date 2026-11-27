//! What pending managed scripts require (`[RequireComponent]`), met before
//! they attach: a required script the entity lacks is staged beside its
//! dependent with its defaults, and a required native component it lacks is
//! added with its defaults, so the attach that follows finds everything in
//! place. A requirement that cannot be met fails its dependent, and whatever
//! requires that dependent, instead of the whole batch.

use std::collections::{BTreeMap, BTreeSet};

use acacia_ecs::IncludeInactive;
use {
    acacia_script_fields::PendingScriptFields,
    acacia_scripting_core::{ManagedScriptStore, ScriptTypeId, ScriptTypeMap},
};

use super::script_type_id_from_name;

/// A pending script left out of the attach because something it requires
/// cannot be added.
#[derive(Debug)]
pub(super) struct PendingRequirementFailure {
    pub(super) entity_bits: u64,
    pub(super) script_name: String,
    pub(super) detail: String,
}

/// What one registered script type requires.
struct Requires {
    name: String,
    scripts: Vec<u64>,
    native: Vec<String>,
}

/// Stage and add what every pending registered script requires, returning
/// the scripts that cannot attach because a requirement cannot be met.
pub(super) fn complete_pending_requirements(
    world: &mut acacia_ecs::World,
) -> Vec<PendingRequirementFailure> {
    let Some(types) = world.get_resource::<ScriptTypeMap>().map(|types| {
        types
            .iter_script_types()
            .filter_map(|id| {
                let requires = Requires {
                    name: types.type_name(*id)?.to_owned(),
                    scripts: types
                        .required_components(*id)
                        .iter()
                        .map(|id| id.0)
                        .collect(),
                    native: types.required_native_components(*id).to_vec(),
                };
                Some((id.0, requires))
            })
            .collect::<BTreeMap<_, _>>()
    }) else {
        return Vec::new();
    };
    if types
        .values()
        .all(|requires| requires.scripts.is_empty() && requires.native.is_empty())
    {
        return Vec::new();
    }

    let mut pending = Vec::new();
    world.for_each_component::<PendingScriptFields>(IncludeInactive, |entity, fields| {
        pending.push((entity, fields.scripts.keys().cloned().collect::<Vec<_>>()));
    });
    let mut failures = Vec::new();
    for (entity, names) in pending {
        failures.extend(complete_entity(world, &types, entity, names));
    }
    failures
}

fn complete_entity(
    world: &mut acacia_ecs::World,
    types: &BTreeMap<u64, Requires>,
    entity: acacia_core::Entity,
    names: Vec<String>,
) -> Vec<PendingRequirementFailure> {
    let registered = |name: &str| {
        let id = script_type_id_from_name(name);
        types
            .get(&id)
            .is_some_and(|requires| requires.name == name)
            .then_some(id)
    };
    let attached = |world: &acacia_ecs::World, id: u64| {
        world
            .get_resource::<ManagedScriptStore>()
            .is_some_and(|store| {
                store
                    .get(entity, ScriptTypeId(id))
                    .is_some_and(|entry| entry.slot().gc_handle != 0)
            })
    };

    let mut staged = names.iter().cloned().collect::<BTreeSet<_>>();
    let mut added = Vec::new();
    let mut failed = BTreeMap::<String, String>::new();
    let mut unvisited = names
        .iter()
        .filter_map(|name| registered(name))
        .collect::<Vec<_>>();
    let mut visited = BTreeSet::new();
    while let Some(id) = unvisited.pop() {
        if !visited.insert(id) {
            continue;
        }
        let dependent = &types[&id];
        for required in &dependent.scripts {
            match types.get(required) {
                Some(requires) if staged.contains(&requires.name) => {}
                Some(_) if attached(world, *required) => {}
                Some(requires) => {
                    staged.insert(requires.name.clone());
                    added.push(requires.name.clone());
                    unvisited.push(*required);
                }
                None => {
                    failed.entry(dependent.name.clone()).or_insert_with(|| {
                        format!("requires script type {required:#x}, which is not registered")
                    });
                }
            }
        }
        for key in &dependent.native {
            if acacia_node::has_component_by_key(world, entity, key) {
                continue;
            }
            if let Err(error) = acacia_node::add_default_component(world, entity, key) {
                failed
                    .entry(dependent.name.clone())
                    .or_insert_with(|| format!("requires '{key}', which cannot be added: {error}"));
            }
        }
    }

    // A script whose requirement failed stays out of the attach, so whatever
    // requires it cannot attach either.
    loop {
        let blocked = staged
            .iter()
            .filter(|name| !failed.contains_key(*name))
            .filter_map(|name| {
                let requires = &types[&registered(name)?];
                requires
                    .scripts
                    .iter()
                    .filter_map(|required| types.get(required))
                    .find(|required| failed.contains_key(&required.name))
                    .map(|required| {
                        (
                            name.clone(),
                            format!("requires {}, which cannot attach", required.name),
                        )
                    })
            })
            .collect::<Vec<_>>();
        if blocked.is_empty() {
            break;
        }
        failed.extend(blocked);
    }

    let added = added
        .into_iter()
        .filter(|name| !failed.contains_key(name))
        .collect::<Vec<_>>();
    if !added.is_empty() {
        let fields = world
            .get_component_mut::<PendingScriptFields>(entity)
            .expect("the entity's pending scripts were just read");
        for name in added {
            let empty = acacia_binary::binary_value::encode_table(&acacia_binary::Table::new())
                .expect("an empty table always encodes");
            fields.insert_authored_fields(name, empty);
        }
    }

    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    failed
        .into_iter()
        .map(|(script_name, detail)| PendingRequirementFailure {
            entity_bits,
            script_name,
            detail,
        })
        .collect()
}

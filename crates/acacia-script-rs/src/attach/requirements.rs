//! What staged native scripts require (`#[script(requires(..))]`), met before
//! they attach: a required Rust script the entity lacks is staged beside its
//! dependent with its field defaults, and a required engine component it lacks
//! is added with its defaults, so the attach that follows finds everything in
//! place. A requirement that cannot be met fails its dependent, and whatever
//! requires that dependent, instead of the whole pass.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use acacia_binary::Table;
use acacia_binary::binary_value::encode_table;
use acacia_ecs::{Entity, World};
use acacia_scripting_core::ScriptTypeId;

use super::{NativeAttachError, NativeAttachFailure, Staged};
use crate::registry::{NativeScriptRegistry, ScriptTypeEntry};

/// Meet what every script in `staged` (sorted by entity) requires, adding the
/// required scripts to `staged` and putting each entity's requirements ahead
/// of what requires them. Returns the scripts that cannot attach, taken out
/// of `staged`, each with why.
pub(super) fn complete_requirements(
    world: &mut World,
    registry: &NativeScriptRegistry,
    staged: &mut Vec<Staged>,
) -> Vec<NativeAttachFailure> {
    if registry.iter().all(|entry| entry.requires().is_empty()) {
        return Vec::new();
    }
    let mut rest = core::mem::take(staged);
    let mut failures = Vec::new();
    while !rest.is_empty() {
        let entity = rest[0].entity;
        let end = rest
            .iter()
            .position(|item| item.entity != entity)
            .unwrap_or(rest.len());
        let tail = rest.split_off(end);
        let (attachable, failed) = complete_entity(world, registry, entity, rest);
        staged.extend(attachable);
        failures.extend(failed);
        rest = tail;
    }
    failures
}

fn complete_entity(
    world: &mut World,
    registry: &NativeScriptRegistry,
    entity: Entity,
    mut items: Vec<Staged>,
) -> (Vec<Staged>, Vec<NativeAttachFailure>) {
    let mut failed = BTreeMap::<String, String>::new();
    let mut unvisited = items.iter().map(|item| item.id).collect::<Vec<_>>();
    let mut visited = BTreeSet::new();
    while let Some(id) = unvisited.pop() {
        if !visited.insert(id.0) {
            continue;
        }
        let Some(dependent) = registry.get(id) else {
            continue;
        };
        for required in dependent.requires() {
            if let Some(entry) = registered(registry, required) {
                let staged = items.iter().any(|item| item.id == entry.type_id());
                if !staged && !attached(world, entity, entry) {
                    items.push(staged_default(entity, entry));
                    unvisited.push(entry.type_id());
                }
            } else if !engine_component_present(world, entity, required)
                && let Err(detail) = add_engine_component(world, entity, required)
            {
                failed
                    .entry(dependent.name().as_str().into())
                    .or_insert(detail);
            }
        }
    }

    // A script whose requirement failed stays out of the attach, so whatever
    // requires it cannot attach either.
    loop {
        let blocked = items
            .iter()
            .filter(|item| !failed.contains_key(&item.name))
            .filter_map(|item| {
                let required = registry
                    .get(item.id)?
                    .requires()
                    .iter()
                    .find(|required| failed.contains_key(*required))?;
                Some((
                    item.name.clone(),
                    format!("requires {required}, which cannot attach"),
                ))
            })
            .collect::<Vec<_>>();
        if blocked.is_empty() {
            break;
        }
        failed.extend(blocked);
    }

    let (failing, attachable): (Vec<_>, Vec<_>) = items
        .into_iter()
        .partition(|item| failed.contains_key(&item.name));
    let failures = failing
        .into_iter()
        .map(|item| NativeAttachFailure {
            entity,
            error: NativeAttachError::UnmetRequirement(failed[&item.name].clone()),
            script: item.name,
        })
        .collect();
    (requirements_first(attachable, registry), failures)
}

/// The registered script `name` names, if it is one.
fn registered<'a>(registry: &'a NativeScriptRegistry, name: &str) -> Option<&'a ScriptTypeEntry> {
    registry
        .get(ScriptTypeId::from_name(name))
        .filter(|entry| entry.name().as_str() == name)
}

fn attached(world: &World, entity: Entity, entry: &ScriptTypeEntry) -> bool {
    entry
        .component_type_id()
        .is_some_and(|cid| world.has_component_by_id(entity, cid))
}

/// A required script staged with no authored fields, so every field keeps its
/// default.
fn staged_default(entity: Entity, entry: &ScriptTypeEntry) -> Staged {
    Staged {
        entity,
        name: entry.name().as_str().into(),
        id: entry.type_id(),
        blob: encode_table(&Table::new()).expect("an empty table always encodes"),
        enabled: true,
        #[cfg(feature = "replication")]
        existing_storage: false,
    }
}

/// Whether `entity` has the engine component registered under `name` or,
/// where the node registry groups it, any member of its group.
fn engine_component_present(world: &World, entity: Entity, name: &str) -> bool {
    let exact = world
        .component_registry()
        .iter()
        .find(|info| info.name == name)
        .is_some_and(|info| world.has_component_by_id(entity, info.type_id));
    #[cfg(feature = "node-components")]
    let exact = exact || {
        let key = acacia_node::default_descriptor_key_for_component(name);
        acacia_node::has_component_by_key(world, entity, key.as_str())
    };
    exact
}

/// Add the engine component registered under `name` to `entity`, every field
/// at its default, through the node component registry.
#[cfg(feature = "node-components")]
fn add_engine_component(world: &mut World, entity: Entity, name: &str) -> Result<(), String> {
    let key = acacia_node::default_descriptor_key_for_component(name);
    acacia_node::add_default_component(world, entity, key.as_str())
        .map(|_| ())
        .map_err(|error| format!("requires '{name}', which cannot be added: {error}"))
}

/// Without the node component registry nothing can build an engine component
/// from its defaults, so a missing one fails the script.
#[cfg(not(feature = "node-components"))]
fn add_engine_component(_world: &mut World, _entity: Entity, name: &str) -> Result<(), String> {
    Err(format!(
        "requires '{name}', which is missing and this host cannot add"
    ))
}

/// `items` (one entity's scripts) by name, except that each script comes
/// after the scripts it requires, so a dependent's `Awake` finds them attached.
fn requirements_first(mut items: Vec<Staged>, registry: &NativeScriptRegistry) -> Vec<Staged> {
    items.sort_by(|left, right| left.name.cmp(&right.name));
    let mut placed = BTreeSet::new();
    let mut order = Vec::with_capacity(items.len());
    for index in 0..items.len() {
        place(index, &items, registry, &mut placed, &mut order);
    }
    let mut slots = items.into_iter().map(Some).collect::<Vec<_>>();
    order
        .into_iter()
        .filter_map(|index| slots[index].take())
        .collect()
}

fn place(
    index: usize,
    items: &[Staged],
    registry: &NativeScriptRegistry,
    placed: &mut BTreeSet<usize>,
    order: &mut Vec<usize>,
) {
    if !placed.insert(index) {
        return;
    }
    if let Some(entry) = registry.get(items[index].id) {
        for required in entry.requires() {
            if let Some(found) = items.iter().position(|item| item.name == *required) {
                place(found, items, registry, placed, order);
            }
        }
    }
    order.push(index);
}

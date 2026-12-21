//! ECS change-detection driver for `acacia-bind-*` and `acacia-items`.
//!
//! Binding slot values and collection records live on each mounted canvas
//! entity as [`UICanvasBindings`] and [`UICanvasCollections`]. Both direct ECS
//! mutations (detected via [`ChangeReader`] / [`Changed`]) and synchronous
//! presentation writes flush through the same element write API and template
//! clone projection.

use acacia_core::Entity;
use acacia_ecs::{ChangeReader, Changed, IncludeInactive, Resource, World};
use acacia_ui_api::UICollectionId;

use crate::components::{UICanvasBindings, UICanvasCollections};
use crate::mounted::{MountedUIInstance, UICollectionRecord, UIDocumentStore};
use crate::presentation::UIBindingValue;
use crate::presentation::binding::{apply_slot_value, validate_slot};
use crate::presentation::collection::{apply_validated_records, validate};

/// Change cursors tracking direct ECS writes to [`UICanvasBindings`] and
/// [`UICanvasCollections`].
#[derive(Debug, Default)]
pub struct UIBindingChangeReaders {
    bindings: ChangeReader,
    collections: ChangeReader,
}

impl Resource for UIBindingChangeReaders {}

impl UIBindingChangeReaders {
    pub fn new() -> Self {
        Self {
            bindings: ChangeReader::from_start(),
            collections: ChangeReader::from_start(),
        }
    }
}

/// Apply any differences between [`UICanvasBindings`] on `state.canvas` and
/// `state.bindings` strictly through the element write API.
pub(crate) fn flush_binding_changes(world: &mut World, state: &mut MountedUIInstance) -> bool {
    let Some(values): Option<Vec<Option<UIBindingValue>>> = world
        .get::<UICanvasBindings>(state.canvas)
        .map(|bindings| bindings.values.clone())
    else {
        return false;
    };
    let mut changed = false;
    let slot_count = state.bindings.len().min(values.len());
    for (slot, next) in values.into_iter().take(slot_count).enumerate() {
        let Some(value) = next else {
            continue;
        };
        if state.bindings[slot].as_ref() == Some(&value) {
            continue;
        }
        if let Err(error) = validate_slot(world, state, slot as u32, &value) {
            tracing::warn!(
                target: "acacia_ui::mount",
                slot,
                ?error,
                "ignored invalid direct UICanvasBindings write"
            );
            continue;
        }
        changed |= apply_slot_value(world, state, slot as u32, value);
    }
    changed
}

/// Apply any differences between [`UICanvasCollections`] on `state.canvas` and
/// `state.collections` by validating and projecting updated records.
pub(crate) fn flush_collection_changes(world: &mut World, state: &mut MountedUIInstance) -> bool {
    let Some(entries): Option<Vec<(UICollectionId, Vec<UICollectionRecord>)>> = world
        .get::<UICanvasCollections>(state.canvas)
        .map(|collections| collections.entries.clone())
    else {
        return false;
    };
    let mut changed = false;
    for (collection, records) in entries {
        if state.collection_records(collection) == Some(records.as_slice()) {
            continue;
        }
        if let Err(error) = validate(world, state, collection, &records) {
            tracing::warn!(
                target: "acacia_ui::mount",
                ?collection,
                ?error,
                "ignored invalid direct UICanvasCollections write"
            );
            continue;
        }
        changed |= apply_validated_records(world, state, collection, records);
    }
    changed
}

/// Flush ECS mutations to [`UICanvasBindings`] and [`UICanvasCollections`]
/// observed via `Changed<...>` filters.
pub fn ui_binding_sync_system(world: &mut World) {
    if !world.resources().contains::<UIBindingChangeReaders>() {
        world.insert_resource(UIBindingChangeReaders::new());
    }
    let mut changed_bindings = Vec::<Entity>::new();
    let mut changed_collections = Vec::<Entity>::new();
    {
        let resources = world.resources();
        let Some(mut readers) = resources.borrow_mut::<UIBindingChangeReaders>() else {
            return;
        };
        world.query_each_tracked::<(Entity, &UICanvasBindings), IncludeInactive, Changed<UICanvasBindings>>(
            &mut readers.bindings,
            |(_, (entity, _))| changed_bindings.push(entity),
        );
        world.query_each_tracked::<(Entity, &UICanvasCollections), IncludeInactive, Changed<UICanvasCollections>>(
            &mut readers.collections,
            |(_, (entity, _))| changed_collections.push(entity),
        );
    }
    for entity in changed_bindings {
        UIDocumentStore::with_instance_mut(world, entity, |world, state| {
            flush_binding_changes(world, state);
        });
    }
    for entity in changed_collections {
        UIDocumentStore::with_instance_mut(world, entity, |world, state| {
            flush_collection_changes(world, state);
        });
    }
}

use acacia_core::__private::collections::HashMap;
use acacia_core::__private::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use acacia_core::Entity;
use acacia_ecs::{Resource, World};

use crate::ScriptTypeId;

#[derive(Clone, Copy, Debug, Default)]
pub struct ScriptTeardownObserverInstalled;

impl Resource for ScriptTeardownObserverInstalled {}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct RetiringScriptAttachment {
    entity: Entity,
    script_type_id: ScriptTypeId,
    attachment_identity: u64,
}

#[derive(Default)]
struct ScriptRetirementState {
    entities: HashMap<Entity, usize>,
    attachments: HashMap<RetiringScriptAttachment, usize>,
}

impl Resource for ScriptRetirementState {}

pub fn is_script_entity_retiring(world: &World, entity: Entity) -> bool {
    world
        .get_resource::<ScriptRetirementState>()
        .is_some_and(|state| state.entities.contains_key(&entity))
}

pub fn is_entity_retiring(world: &World, entity: Entity) -> bool {
    is_script_entity_retiring(world, entity)
}

pub fn mark_entity_retiring(world: &mut World, entity: Entity) {
    ensure_retirement_state(world);
    *world
        .resource_mut::<ScriptRetirementState>()
        .entities
        .entry(entity)
        .or_insert(0) += 1;
}

pub fn unmark_entity_retiring(world: &mut World, entity: Entity) {
    finish_entity_retirement(world, entity);
}

pub fn clear_retiring_entities(world: &mut World) {
    let remove_state = {
        let Some(state) = world.get_resource_mut::<ScriptRetirementState>() else {
            return;
        };
        state.entities.clear();
        state.attachments.is_empty()
    };
    if remove_state {
        world.remove_resource::<ScriptRetirementState>();
    }
}

pub fn is_script_attachment_retiring(
    world: &World,
    entity: Entity,
    script_type_id: ScriptTypeId,
    attachment_identity: u64,
) -> bool {
    world
        .get_resource::<ScriptRetirementState>()
        .is_some_and(|state| {
            state.entities.contains_key(&entity)
                || state.attachments.contains_key(&RetiringScriptAttachment {
                    entity,
                    script_type_id,
                    attachment_identity,
                })
        })
}

pub fn with_script_entity_retiring<R>(
    world: &mut World,
    entity: Entity,
    operation: impl FnOnce(&mut World) -> R,
) -> R {
    ensure_retirement_state(world);
    *world
        .resource_mut::<ScriptRetirementState>()
        .entities
        .entry(entity)
        .or_insert(0) += 1;

    let result = catch_unwind(AssertUnwindSafe(|| operation(world)));
    finish_entity_retirement(world, entity);
    match result {
        Ok(value) => value,
        Err(payload) => resume_unwind(payload),
    }
}

pub fn with_script_attachment_retiring<R>(
    world: &mut World,
    entity: Entity,
    script_type_id: ScriptTypeId,
    attachment_identity: u64,
    operation: impl FnOnce(&mut World) -> R,
) -> R {
    let attachment = RetiringScriptAttachment {
        entity,
        script_type_id,
        attachment_identity,
    };
    ensure_retirement_state(world);
    *world
        .resource_mut::<ScriptRetirementState>()
        .attachments
        .entry(attachment)
        .or_insert(0) += 1;

    let result = catch_unwind(AssertUnwindSafe(|| operation(world)));
    finish_attachment_retirement(world, attachment);
    match result {
        Ok(value) => value,
        Err(payload) => resume_unwind(payload),
    }
}

fn ensure_retirement_state(world: &mut World) {
    if world.get_resource::<ScriptRetirementState>().is_none() {
        world.insert_resource(ScriptRetirementState::default());
    }
}

fn finish_entity_retirement(world: &mut World, entity: Entity) {
    finish_retirement(world, |state| {
        let Some(count) = state.entities.get_mut(&entity) else {
            return;
        };
        *count -= 1;
        if *count == 0 {
            state.entities.remove(&entity);
        }
    });
}

fn finish_attachment_retirement(world: &mut World, attachment: RetiringScriptAttachment) {
    finish_retirement(world, |state| {
        let Some(count) = state.attachments.get_mut(&attachment) else {
            return;
        };
        *count -= 1;
        if *count == 0 {
            state.attachments.remove(&attachment);
        }
    });
}

fn finish_retirement(world: &mut World, finish: impl FnOnce(&mut ScriptRetirementState)) {
    let empty = {
        let Some(state) = world.get_resource_mut::<ScriptRetirementState>() else {
            return;
        };
        finish(state);
        state.entities.is_empty() && state.attachments.is_empty()
    };
    if empty {
        world.remove_resource::<ScriptRetirementState>();
    }
}

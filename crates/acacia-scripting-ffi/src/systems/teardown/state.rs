use std::collections::HashSet;

use acacia_core::Entity;
use acacia_ecs::{Resource, World};
use acacia_scripting_core::ScriptTypeId;
use acacia_scripting_core::script_teardown::is_script_entity_retiring;

#[derive(Default)]
struct ScriptTeardownState {
    retiring_scripts: HashSet<(Entity, ScriptTypeId)>,
    reserved_scripts: HashSet<(Entity, ScriptTypeId)>,
    play_teardown: bool,
}

impl Resource for ScriptTeardownState {}

pub(crate) fn is_managed_play_teardown_active(world: &World) -> bool {
    world
        .get_resource::<ScriptTeardownState>()
        .is_some_and(|state| state.play_teardown)
}

pub fn begin_managed_play_teardown(
    world: &mut World,
    targets: &[(Entity, ScriptTypeId)],
) -> Result<(), &'static str> {
    let mut state = world
        .remove_resource::<ScriptTeardownState>()
        .unwrap_or_default();
    state
        .retiring_scripts
        .retain(|(candidate, _)| world.is_alive(*candidate));
    state
        .reserved_scripts
        .retain(|(candidate, _)| world.is_alive(*candidate));
    if state.play_teardown {
        world.insert_resource(state);
        return Err("managed play teardown is already active");
    }
    if targets.iter().any(|target| {
        is_script_entity_retiring(world, target.0)
            || state.retiring_scripts.contains(target)
            || !world.is_alive(target.0)
    }) {
        world.insert_resource(state);
        return Err("managed play teardown target is already retiring or dead");
    }
    state.play_teardown = true;
    state.reserved_scripts.extend(targets.iter().copied());
    world.insert_resource(state);
    Ok(())
}

pub fn end_managed_play_teardown(world: &mut World) {
    if let Some(state) = world.get_resource_mut::<ScriptTeardownState>() {
        state.play_teardown = false;
        state.reserved_scripts.clear();
    }
}

pub(crate) fn clear_script_teardown_state(world: &mut World) {
    world.remove_resource::<ScriptTeardownState>();
}

pub(crate) fn begin_script_retirement(
    world: &mut World,
    entity: Entity,
    script_type_id: ScriptTypeId,
) -> bool {
    let mut state = world
        .remove_resource::<ScriptTeardownState>()
        .unwrap_or_default();
    state
        .retiring_scripts
        .retain(|(candidate, _)| world.is_alive(*candidate));
    let target = (entity, script_type_id);
    let inserted =
        if is_script_entity_retiring(world, entity) || state.retiring_scripts.contains(&target) {
            false
        } else if state.reserved_scripts.remove(&target) {
            state.retiring_scripts.insert(target)
        } else if state.play_teardown {
            false
        } else {
            state.retiring_scripts.insert(target)
        };
    world.insert_resource(state);
    inserted
}

pub(crate) fn finish_script_retirement(
    world: &mut World,
    entity: Entity,
    script_type_id: ScriptTypeId,
) {
    if let Some(state) = world.get_resource_mut::<ScriptTeardownState>() {
        state.retiring_scripts.remove(&(entity, script_type_id));
    }
}

pub(crate) fn is_script_retiring(
    world: &World,
    entity: Entity,
    script_type_id: ScriptTypeId,
) -> bool {
    world
        .get_resource::<ScriptTeardownState>()
        .is_some_and(|state| {
            is_script_entity_retiring(world, entity)
                || state.retiring_scripts.contains(&(entity, script_type_id))
                || state.reserved_scripts.contains(&(entity, script_type_id))
        })
}

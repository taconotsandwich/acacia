use crate::ScriptTypeId;
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;
use std::collections::HashMap;

#[derive(Default)]
struct ManagedComponentIds(HashMap<ScriptTypeId, ComponentTypeId>);
impl acacia_ecs::Resource for ManagedComponentIds {}

pub fn component_id(world: &World, script_type: ScriptTypeId) -> Option<ComponentTypeId> {
    world
        .get_resource::<ManagedComponentIds>()?
        .0
        .get(&script_type)
        .copied()
}

/// Install the script's zero-sized ECS attachment. Reload adoption preserves it.
pub fn attach(world: &mut World, entity: Entity, script_type: ScriptTypeId, enabled: bool) {
    if world.get_resource::<ManagedComponentIds>().is_none() {
        world.insert_resource(ManagedComponentIds::default());
    }
    let id = *world
        .resource_mut::<ManagedComponentIds>()
        .0
        .entry(script_type)
        .or_insert_with(ComponentTypeId::next_dynamic);
    if world.component_registry().get(id).is_none() {
        world
            .component_registry_mut()
            .register_typed_by_id::<()>(id, "ManagedScript");
        world.component_registry_mut().register_dynamic_enablement(id);
    }
    if !world.has_component_by_id(entity, id) {
        world
            .add_boxed_component_by_id(entity, id, Box::new(()))
            .expect("managed script entity must be alive");
    }
    world.set_instance_enabled_by_id(entity, id, 0, enabled);
}

pub fn remove(world: &mut World, entity: Entity, script_type: ScriptTypeId) {
    if let Some(id) = component_id(world, script_type) {
        let _ = world.remove_component_by_id(entity, id);
    }
}

pub fn is_enabled(world: &World, entity: Entity, script_type: ScriptTypeId) -> bool {
    component_id(world, script_type).is_some_and(|component| is_component_enabled(world, entity, component))
}

/// Whether `entity` carries the script attachment `component` and it is
/// enabled. `component` is what [`component_id`] gave for the script type; a
/// caller that asks for many scripts of one type resolves it once.
#[expect(
    clippy::disallowed_methods,
    reason = "managed scripts keep their enable state in this component"
)]
pub fn is_component_enabled(world: &World, entity: Entity, component: ComponentTypeId) -> bool {
    world.is_instance_enabled_by_id(entity, component, 0)
}

#[expect(
    clippy::disallowed_methods,
    reason = "managed scripts keep their enable state in this component"
)]
pub fn set_enabled(world: &mut World, entity: Entity, script_type: ScriptTypeId, enabled: bool) -> Option<bool> {
    let id = component_id(world, script_type)?;
    if !world.has_component_by_id(entity, id) {
        return None;
    }
    let previous = world.is_instance_enabled_by_id(entity, id, 0);
    world.set_instance_enabled_by_id(entity, id, 0, enabled);
    if previous != enabled
        && let Some(mut store) = world.get_resource_mut::<crate::ManagedScriptStore>()
    {
        store.bump_dispatch_state_revision();
    }
    Some(previous)
}

#[cfg(test)]
#[path = "tests/managed_component.rs"]
mod tests;

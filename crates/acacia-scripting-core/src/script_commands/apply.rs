#[cfg(all(feature = "managed", feature = "dimension-2d"))]
use glam::Vec2;
use std::collections::VecDeque;

use super::{CoreCommand, DeferredCommandScope};
use crate::status::StatusCode;

struct PendingCommands {
    world: *mut acacia_ecs::World,
    commands: VecDeque<CoreCommand>,
}

impl PendingCommands {
    fn new(world: &mut acacia_ecs::World, commands: Vec<CoreCommand>) -> Self {
        Self {
            world,
            commands: commands.into(),
        }
    }

    fn pop_front(&mut self) -> Option<CoreCommand> {
        self.commands.pop_front()
    }

    fn extend(&mut self, commands: Vec<CoreCommand>) {
        self.commands.extend(commands);
    }
}

impl Drop for PendingCommands {
    fn drop(&mut self) {
        for command in self.commands.drain(..) {
            if let CoreCommand::CloneRecursiveInto { root, .. } = command {
                // SAFETY: `apply_core_commands` keeps the world exclusively
                // borrowed while this queue is live.
                unsafe {
                    (*self.world).release_reserved_entity(root);
                }
            }
        }
    }
}

#[cfg(feature = "managed")]
fn apply_deferred_component_value(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    value: super::DeferredComponentValue,
    apply: impl FnOnce(
        &mut acacia_ecs::World,
        acacia_core::Entity,
        acacia_core::ComponentTypeId,
        *const u8,
        usize,
    ) -> bool,
) {
    let component_id = value.component_id();
    let taken = if world.is_alive(entity) {
        let data = value.data();
        apply(world, entity, component_id, data.as_ptr(), data.len())
    } else {
        false
    };

    if !taken {
        let Some(info) = world.component_registry().get(component_id) else {
            return;
        };
        let Some(drop_fn) = info.drop_fn else {
            return;
        };
        if value.data().len() != info.layout.size() {
            // A differently-sized buffer is not a value of this registered
            // type, so its destructor cannot be run soundly.
            return;
        }
        let layout = info.layout;
        let allocation_layout =
            std::alloc::Layout::from_size_align(layout.size().max(1), layout.align())
                .expect("registered component layout must remain valid");
        // SAFETY: `allocation_layout` is derived from the valid registered
        // component layout and has nonzero size.
        let drop_data = unsafe { std::alloc::alloc(allocation_layout) };
        if drop_data.is_null() {
            std::alloc::handle_alloc_error(allocation_layout);
        }
        // SAFETY: registration gives the representation `layout`, and
        // `DeferredComponentValue` contains one complete, valid value for that
        // registration. `drop_data` is aligned for and large enough to hold it.
        unsafe {
            std::ptr::copy_nonoverlapping(value.data().as_ptr(), drop_data, layout.size());
        }
        let drop_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            // SAFETY: `drop_data` now contains the complete, aligned, owned
            // representation described by the registration. The world did not
            // take it, and the registered drop function drops exactly one value
            // in place without deallocating its storage.
            unsafe { drop_fn(drop_data) };
        }));
        // SAFETY: `drop_data` was allocated above with `allocation_layout`, and
        // the registered drop function does not deallocate component storage.
        unsafe { std::alloc::dealloc(drop_data, allocation_layout) };
        if let Err(payload) = drop_result {
            std::panic::resume_unwind(payload);
        }
    }
}

/// Apply a vector of core commands to the world.
pub fn apply_core_commands(
    world: &mut acacia_ecs::World,
    commands: Vec<CoreCommand>,
) -> StatusCode {
    // SAFETY: `world` remains exclusively borrowed for this function, and the
    // scope is committed before it returns.
    let mut scope = unsafe { DeferredCommandScope::enter_raw(world as *mut acacia_ecs::World) };
    let mut commands = PendingCommands::new(world, commands);
    let mut first_error = StatusCode::Ok;
    while let Some(cmd) = commands.pop_front() {
        match cmd {
            #[cfg(feature = "managed")]
            CoreCommand::Despawn(entity) => {
                // Managed script teardown fires via the World despawn observer,
                // inside `despawn`, before the entity's storage is removed.
                if !crate::script_teardown::is_entity_retiring(world, entity) {
                    world.despawn(entity);
                }
            }
            CoreCommand::DespawnRecursive(entity) => {
                // Managed script teardown fires via the World despawn observer,
                // once per entity in the subtree.
                if !crate::script_teardown::is_entity_retiring(world, entity) {
                    world.despawn_recursive(entity);
                }
            }
            CoreCommand::DespawnDelayed { entity, delay_secs } => {
                // Mirror the ECS `DespawnDelayedCommand`: only a still-alive
                // entity gets a timer (an earlier command in this same drain may
                // have despawned it). The caller captured the subtree at call
                // time and enqueued one command per node.
                if world.is_alive(entity) {
                    world.push_delayed_destroy(entity, delay_secs);
                }
            }
            CoreCommand::SetParent { child, parent } => {
                if world.validate_parent_assignment(child, parent).is_ok()
                    && crate::node_guard::edge_allowed(world, child, parent)
                {
                    // Defense-in-depth: the FFI setter rejects dimension-edge
                    // violations up front; never wire a violating edge here.
                    world.set_parent(child, parent);
                }
            }
            #[cfg(feature = "managed")]
            CoreCommand::RemoveParent(child) => {
                if world.is_alive(child) {
                    world.remove_parent(child);
                }
            }
            #[cfg(feature = "managed")]
            CoreCommand::InsertComponentById { entity, value } => {
                apply_deferred_component_value(
                    world,
                    entity,
                    value,
                    |world, entity, component_id, data, data_len| {
                        // SAFETY: the deferred value is the complete, valid,
                        // independently owned representation registered for
                        // `component_id`.
                        unsafe { world.add_component_by_id(entity, component_id, data, data_len) }
                            .is_ok()
                    },
                );
            }
            #[cfg(feature = "managed")]
            CoreCommand::RemoveComponentById {
                entity,
                component_id,
            } => {
                if world.is_alive(entity) {
                    let _ = world.remove_component_by_id(entity, component_id);
                }
            }
            CoreCommand::SetActive { entity, active } => {
                if world.is_alive(entity) {
                    world.set_active(entity, active);
                }
            }
            CoreCommand::CloneRecursiveInto { source, root } => {
                // Both must still be alive at flush: the prototype may have been
                // destroyed and the reserved root may have been destroyed by an
                // earlier command in this same drain.
                if world.is_alive(root) && !world.is_alive(source) {
                    let status = StatusCode::EntityDead;
                    super::record_command_failure(
                        status,
                        format!("cannot clone dead source entity {source:?}"),
                    );
                    let _ = world.despawn(root);
                    if first_error == StatusCode::Ok {
                        first_error = status;
                    }
                } else if world.is_alive(source) && world.is_alive(root) {
                    let status = super::preflight_recursive_clone(world, source);
                    if status == StatusCode::Ok {
                        world.clone_entity_recursive_into(source, root);
                    } else {
                        let _ = world.despawn(root);
                        if first_error == StatusCode::Ok {
                            first_error = status;
                        }
                    }
                }
            }
            #[cfg(all(feature = "managed", feature = "dimension-3d"))]
            CoreCommand::SetTransform { entity, transform } => {
                if world.is_alive(entity) {
                    let lt: acacia_ecs::transform3d::LocalTransform3D = transform.into();
                    // Mutate in place when the component already exists so the
                    // structural epoch remains stable. Mutable access is recorded
                    // in the ECS change journal for transform propagation.
                    if let Some(existing) =
                        world.get_component_mut::<acacia_ecs::transform3d::LocalTransform3D>(entity)
                    {
                        *existing = lt;
                    } else if crate::node_guard::transform_insert_allowed(
                        world,
                        entity,
                        crate::node_guard::DIMENSION_3D,
                    ) {
                        // The authoritative caller-facing rejection happens at the
                        // FFI setter; this is defense-in-depth so a stale or
                        // direct-enqueued command never adds a 3D transform to a
                        // general or 2D node.
                        world.add_component(entity, lt);
                    }
                }
            }
            #[cfg(all(feature = "managed", feature = "dimension-3d"))]
            CoreCommand::SetPosition { entity, position } => {
                if world.is_alive(entity) {
                    if let Some(lt) =
                        world.get_component_mut::<acacia_ecs::transform3d::LocalTransform3D>(entity)
                    {
                        lt.position = glam::Vec3::new(position[0], position[1], position[2]);
                    }
                }
            }
            #[cfg(all(feature = "managed", feature = "dimension-2d"))]
            CoreCommand::SetTransform2D { entity, transform } => {
                if world.is_alive(entity) {
                    let lt = acacia_ecs::transform2d::LocalTransform2D {
                        position: Vec2::new(transform.position.x, transform.position.y),
                        rotation: transform.rotation,
                        scale: Vec2::new(transform.scale.x, transform.scale.y),
                    };
                    if let Some(existing) =
                        world.get_component_mut::<acacia_ecs::transform2d::LocalTransform2D>(entity)
                    {
                        *existing = lt;
                    } else if crate::node_guard::transform_insert_allowed(
                        world,
                        entity,
                        crate::node_guard::DIMENSION_2D,
                    ) {
                        // Defense-in-depth: the FFI setter is the authoritative
                        // rejection point; never insert a 2D transform onto a
                        // general or 3D node here.
                        world.add_component(entity, lt);
                    }
                }
            }
            #[cfg(all(feature = "managed", feature = "dimension-2d"))]
            CoreCommand::SetPosition2D { entity, position } => {
                if world.is_alive(entity) {
                    if let Some(lt) =
                        world.get_component_mut::<acacia_ecs::transform2d::LocalTransform2D>(entity)
                    {
                        lt.position = Vec2::new(position[0], position[1]);
                    }
                }
            }
            #[cfg(all(feature = "managed", feature = "dimension-2d"))]
            CoreCommand::SetRotation2D { entity, rotation } => {
                if world.is_alive(entity) {
                    if let Some(lt) =
                        world.get_component_mut::<acacia_ecs::transform2d::LocalTransform2D>(entity)
                    {
                        lt.rotation = rotation;
                    }
                }
            }
            #[cfg(all(feature = "managed", feature = "dimension-2d"))]
            CoreCommand::SetCamera2D { entity, camera } => {
                if world.is_alive(entity) {
                    crate::ffi::camera_2d::write_camera_2d(world, entity, camera);
                }
            }
            #[cfg(feature = "managed")]
            CoreCommand::SetName { entity, name } => {
                if world.is_alive(entity) {
                    world.add_component(entity, acacia_ecs::tags::Name(name));
                }
            }
            #[cfg(feature = "managed")]
            CoreCommand::AddInstanceById { entity, value } => {
                apply_deferred_component_value(
                    world,
                    entity,
                    value,
                    |world, entity, component_id, data, data_len| {
                        // SAFETY: the deferred value is the complete, valid,
                        // independently owned representation registered for
                        // `component_id`.
                        unsafe { world.add_instance_by_id(entity, component_id, data, data_len) }
                            .is_ok()
                    },
                );
            }
            #[cfg(feature = "managed")]
            CoreCommand::RemoveInstanceById {
                entity,
                component_id,
                extra_index,
            } => {
                if world.is_alive(entity) {
                    world.remove_instance_by_id(entity, component_id, extra_index);
                }
            }
        }
        commands.extend(scope.take_pending());
    }
    scope.commit();
    first_error
}

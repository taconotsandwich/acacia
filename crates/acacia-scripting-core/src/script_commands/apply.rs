use alloc::collections::VecDeque;
use alloc::format;
use alloc::vec::Vec;
#[cfg(all(feature = "managed", feature = "dimension-2d"))]
use glam::Vec2;

#[cfg(feature = "managed")]
use acacia_core::__private::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
#[cfg(feature = "managed")]
use alloc::vec;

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
            for &entity in command.reserved_entities() {
                // SAFETY: `apply_core_commands` keeps the world exclusively
                // borrowed while this queue is live.
                unsafe {
                    (*self.world).release_reserved_entity(entity);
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
        &[u8],
    ) -> bool,
) {
    let component_id = value.component_id();
    let taken = if world.is_alive(entity) {
        let data = value.data();
        apply(world, entity, component_id, data)
    } else {
        false
    };

    if !taken {
        let Some(info) = world.component_registry().get(component_id) else {
            return;
        };
        let Some(drop_fn) = info.drop_fn.as_ref() else {
            return;
        };
        if value.data().len() != info.layout.size() {
            // A differently-sized buffer is not a value of this registered
            // type, so its destructor cannot be run soundly.
            return;
        }
        let layout = info.layout;
        let mut buf = vec![0u8; layout.size() + layout.align() - 1];
        let base = (layout.align() - (buf.as_ptr() as usize % layout.align())) % layout.align();
        let staged = &mut buf[base..base + layout.size()];
        staged.copy_from_slice(value.data());
        let drop_result = catch_unwind(AssertUnwindSafe(|| {
            drop_fn.call(staged);
        }));
        // The registered drop function destroys the staged value but does not
        // deallocate its storage; `buf` owns and frees that storage.
        if let Err(payload) = drop_result {
            resume_unwind(payload);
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
            CoreCommand::World(command) => {
                let status = command.apply(world);
                if first_error == StatusCode::Ok {
                    first_error = status;
                }
            }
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
            CoreCommand::DespawnRecursiveDelayed { entity, delay_secs } => {
                // The subtree is collected here, when the command applies, so
                // children that earlier commands in this drain attached (a
                // queued spawn's hierarchy, a reparent) get timers too. An
                // entity an earlier command despawned gets none.
                world.push_delayed_destroy_recursive(entity, delay_secs);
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
                    |world, entity, component_id, data| {
                        world
                            .add_component_by_id(entity, component_id, data)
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
            #[cfg(feature = "managed")]
            CoreCommand::SetComponentEnabled {
                entity,
                component_id,
                enabled,
            } => {
                world.set_instance_enabled_by_id(entity, component_id, 0, enabled);
            }
            CoreCommand::SetActive { entity, active } => {
                if world.is_alive(entity) {
                    super::activity::set_active(world, entity, active);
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
            CoreCommand::TeleportTransform { entity, transform } => {
                let status = if !crate::node_guard::transform_insert_allowed(
                    world,
                    entity,
                    crate::node_guard::DIMENSION_3D,
                ) {
                    crate::error_buffer::set_last_error(
                        "cannot teleport a node of a different dimension",
                    );
                    StatusCode::DimensionMismatch
                } else {
                    crate::ffi::transform3d::teleport_status(
                        world.teleport_transform_3d(entity, transform.into()),
                    )
                };
                if first_error == StatusCode::Ok {
                    first_error = status;
                }
                if status == StatusCode::NotReady {
                    // An accepted teleport crossed the shared render seal.
                    // Fail this batch through the existing managed fatal owner.
                    crate::script_fatal::report(crate::script_fatal::EngineAccessFatal {
                        violation: crate::script_fatal::EngineAccessViolation::Unknown,
                        entity_bits: crate::types::FfiEntity::from(entity).0,
                        script_type_id: 0,
                        message: format!(
                            "accepted transform teleport was refused during command flush: {}",
                            crate::error_buffer::peek_last_error(),
                        ),
                    });
                    break;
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
                    |world, entity, component_id, data| {
                        world.add_instance_by_id(entity, component_id, data).is_ok()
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

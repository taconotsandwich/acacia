use alloc::collections::VecDeque;
use alloc::format;
use alloc::vec::Vec;
#[cfg(all(feature = "managed", feature = "dimension-2d"))]
use glam::Vec2;

#[cfg(feature = "managed")]
use acacia_core::__private::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
#[cfg(feature = "managed")]
use alloc::vec;

use super::{CoreCommand, DeferredWorldScope};
use crate::status::StatusCode;

/// The commands an apply pass has yet to run, queued over the pass's deferred
/// scope: dropping the queue early releases their reservations through the
/// world that scope owns.
struct PendingCommands<'s, 'w> {
    scope: &'s mut DeferredWorldScope<'w>,
    commands: VecDeque<CoreCommand>,
}

impl PendingCommands<'_, '_> {
    fn pop_front(&mut self) -> Option<CoreCommand> {
        self.commands.pop_front()
    }

    fn world(&mut self) -> &mut acacia_ecs::World {
        self.scope.world()
    }

    /// Queue the commands that the last applied command buffered.
    fn take_pending(&mut self) {
        let pending = self.scope.take_pending();
        self.commands.extend(pending);
    }
}

impl Drop for PendingCommands<'_, '_> {
    fn drop(&mut self) {
        for command in self.commands.drain(..) {
            for &entity in command.reserved_entities() {
                self.scope.world().release_reserved_entity(entity);
            }
        }
    }
}

#[cfg(feature = "managed")]
fn apply_deferred_component_value(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    value: super::DeferredComponentValue,
    apply: impl FnOnce(&mut acacia_ecs::World, acacia_core::Entity, acacia_core::ComponentTypeId, &[u8]) -> bool,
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

/// Report the failure of one applied command and keep the pass's first.
fn settle(first_error: &mut StatusCode, status: StatusCode) {
    if status == StatusCode::Ok {
        return;
    }
    super::report_queued_failure(status);
    if *first_error == StatusCode::Ok {
        *first_error = status;
    }
}

/// Apply a vector of core commands to the world. A command that fails is
/// reported to the enclosing `CommandStatusScope`, or logged when there is none,
/// and the rest still apply. Returns the first failure.
pub fn apply_core_commands(world: &mut acacia_ecs::World, commands: Vec<CoreCommand>) -> StatusCode {
    let mut scope = DeferredWorldScope::enter(world);
    let mut commands = PendingCommands {
        scope: &mut scope,
        commands: commands.into(),
    };
    let mut first_error = StatusCode::Ok;
    while let Some(cmd) = commands.pop_front() {
        let world = commands.world();
        match cmd {
            CoreCommand::World(command) => {
                settle(&mut first_error, command.apply(world));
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
                    && acacia_script_fields::node_guard::edge_allowed(world, child, parent)
                {
                    // Defense-in-depth: the FFI setter rejects dimension-edge
                    // violations up front; never wire a violating edge here.
                    world.set_parent(child, parent);
                }
            }
            CoreCommand::RemoveParent(child) => {
                if world.is_alive(child) {
                    world.remove_parent(child);
                }
            }
            CoreCommand::ReparentKeepingWorldPose { child, parent } => {
                settle(
                    &mut first_error,
                    super::reparent_keeping_world_pose(world, child, parent),
                );
            }
            #[cfg(feature = "managed")]
            CoreCommand::InsertComponentById { entity, value } => {
                apply_deferred_component_value(world, entity, value, |world, entity, component_id, data| {
                    world.add_component_by_id(entity, component_id, data).is_ok()
                });
            }
            #[cfg(feature = "managed")]
            CoreCommand::RemoveComponentById { entity, component_id } => {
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
                    super::record_command_failure(status, format!("cannot clone dead source entity {source:?}"));
                    settle(&mut first_error, status);
                    let _ = world.despawn(root);
                } else if world.is_alive(source) && world.is_alive(root) {
                    let status = super::preflight_recursive_clone(world, source);
                    if status == StatusCode::Ok {
                        world.clone_entity_recursive_into(source, root);
                    } else {
                        settle(&mut first_error, status);
                        let _ = world.despawn(root);
                    }
                }
            }
            #[cfg(all(feature = "managed", feature = "dimension-3d"))]
            CoreCommand::SetTransform { entity, transform } => {
                if world.is_alive(entity) {
                    let lt: acacia_ecs::transform3d::Transform3D = transform.into();
                    // Write in place when the component already exists so the
                    // structural epoch remains stable. The write marks the row
                    // changed, which transform propagation reads.
                    if let Some(mut existing) = world.get_component_mut::<acacia_ecs::transform3d::Transform3D>(entity)
                    {
                        *existing = lt;
                    } else if acacia_script_fields::node_guard::transform_insert_allowed(
                        world,
                        entity,
                        acacia_script_fields::node_guard::DIMENSION_3D,
                    ) {
                        // The authoritative caller-facing rejection happens at the
                        // FFI setter; this is defense-in-depth so a stale or
                        // direct-enqueued command never adds a 3D transform to a
                        // general or 2D node.
                        world.add_component(entity, lt);
                    }
                }
            }
            #[cfg(feature = "dimension-3d")]
            CoreCommand::TeleportTransform { entity, transform } => {
                let status = if !acacia_script_fields::node_guard::transform_insert_allowed(
                    world,
                    entity,
                    acacia_script_fields::node_guard::DIMENSION_3D,
                ) {
                    crate::error_buffer::set_last_error("cannot teleport a node of a different dimension");
                    StatusCode::DimensionMismatch
                } else {
                    super::teleport_status(world.teleport_transform_3d(entity, transform))
                };
                settle(&mut first_error, status);
                #[cfg(feature = "managed")]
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
                if world.is_alive(entity)
                    && let Some(mut lt) = world.get_component_mut::<acacia_ecs::transform3d::Transform3D>(entity)
                {
                    lt.set_local_position(glam::Vec3::new(position[0], position[1], position[2]));
                }
            }
            #[cfg(all(feature = "managed", feature = "dimension-2d"))]
            CoreCommand::SetTransform2D { entity, transform } => {
                if world.is_alive(entity) {
                    let lt = acacia_ecs::transform2d::Transform2D::identity()
                        .with_local_position(Vec2::new(transform.position.x, transform.position.y))
                        .with_local_rotation(transform.rotation)
                        .with_local_scale(Vec2::new(transform.scale.x, transform.scale.y));
                    if let Some(mut existing) = world.get_component_mut::<acacia_ecs::transform2d::Transform2D>(entity)
                    {
                        *existing = lt;
                    } else if acacia_script_fields::node_guard::transform_insert_allowed(
                        world,
                        entity,
                        acacia_script_fields::node_guard::DIMENSION_2D,
                    ) {
                        // Defense-in-depth: the FFI setter is the authoritative
                        // rejection point; never insert a 2D transform onto a
                        // general or 3D node here.
                        world.add_component(entity, lt);
                    }
                }
            }
            #[cfg(feature = "dimension-2d")]
            CoreCommand::TeleportTransform2D { entity, transform } => {
                let status = if !acacia_script_fields::node_guard::transform_insert_allowed(
                    world,
                    entity,
                    acacia_script_fields::node_guard::DIMENSION_2D,
                ) {
                    crate::error_buffer::set_last_error("cannot teleport a node of a different dimension");
                    StatusCode::DimensionMismatch
                } else {
                    super::teleport_status(world.teleport_transform_2d(entity, transform))
                };
                settle(&mut first_error, status);
                #[cfg(feature = "managed")]
                if status == StatusCode::NotReady {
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
            #[cfg(all(feature = "managed", feature = "dimension-2d"))]
            CoreCommand::SetPosition2D { entity, position } => {
                if world.is_alive(entity)
                    && let Some(mut lt) = world.get_component_mut::<acacia_ecs::transform2d::Transform2D>(entity)
                {
                    lt.set_local_position(Vec2::new(position[0], position[1]));
                }
            }
            #[cfg(all(feature = "managed", feature = "dimension-2d"))]
            CoreCommand::SetRotation2D { entity, rotation } => {
                if world.is_alive(entity)
                    && let Some(mut lt) = world.get_component_mut::<acacia_ecs::transform2d::Transform2D>(entity)
                {
                    lt.set_local_rotation(rotation);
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
                apply_deferred_component_value(world, entity, value, |world, entity, component_id, data| {
                    world.add_instance_by_id(entity, component_id, data).is_ok()
                });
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
        commands.take_pending();
    }
    drop(commands);
    scope.commit();
    first_error
}

use alloc::format;
use alloc::vec::Vec;
use core::cell::RefCell;

#[cfg(feature = "managed")]
use alloc::string::String;

#[cfg(all(feature = "managed", feature = "dimension-2d"))]
use crate::types::FfiTransform2D;
#[cfg(all(feature = "managed", feature = "dimension-3d"))]
use crate::types::FfiTransform3D;
#[cfg(feature = "managed")]
use acacia_core::ComponentTypeId;
use acacia_core::Entity;

use crate::status::StatusCode;

#[path = "script_commands/command_status.rs"]
mod command_status;
pub use command_status::CommandStatusScope;
use command_status::{record_command_failure, report_queued_failure};
#[cfg(feature = "managed")]
mod overlays;
#[cfg(all(feature = "managed", feature = "dimension-2d"))]
pub use overlays::PendingTransform2D;
#[cfg(all(feature = "managed", feature = "dimension-3d"))]
pub use overlays::PendingTransform3D;
#[cfg(feature = "managed")]
pub use overlays::lifecycle_and_transforms::{begin_script_overlay, end_script_overlay};
#[cfg(all(feature = "managed", feature = "dimension-3d"))]
pub use overlays::lifecycle_and_transforms::{
    overlay_get, overlay_record_position, overlay_record_transform, transform_or_parent_overlay_is_empty,
};
#[cfg(all(feature = "managed", feature = "dimension-2d"))]
pub use overlays::lifecycle_and_transforms::{
    overlay_get_2d, overlay_record_position_2d, overlay_record_rotation_2d, overlay_record_transform_2d,
    transform_2d_or_parent_overlay_is_empty,
};
#[cfg(feature = "managed")]
pub use overlays::{
    overlay_change_value, overlay_get_active, overlay_get_bytes, overlay_get_component_enabled, overlay_get_name,
    overlay_get_parent, overlay_get_value, overlay_observe_value, overlay_read_value, overlay_record_active,
    overlay_record_bytes, overlay_record_component_enabled, overlay_record_name, overlay_record_parent,
    overlay_record_value, overlay_update_value,
};
#[path = "script_commands/activity.rs"]
mod activity;
pub use activity::register_activity_observer;
#[path = "script_commands/apply.rs"]
mod apply;
pub use apply::apply_core_commands;
#[path = "script_commands/scope.rs"]
mod scope;
pub use scope::{DeferredCommandScope, DeferredWorldScope};
#[path = "script_commands/world_command.rs"]
mod world_command;
pub use world_command::WorldCommand;

/// An owned, type-erased component value staged for deferred insertion.
///
/// The world validates the component id and byte length when the value is
/// applied.
#[cfg(feature = "managed")]
#[doc(hidden)]
#[derive(Debug)]
pub struct DeferredComponentValue {
    component_id: ComponentTypeId,
    data: Vec<u8>,
}

#[cfg(feature = "managed")]
impl DeferredComponentValue {
    pub(crate) fn new(component_id: ComponentTypeId, data: Vec<u8>) -> Self {
        Self { component_id, data }
    }

    pub(crate) fn component_id(&self) -> ComponentTypeId {
        self.component_id
    }

    pub(crate) fn data(&self) -> &[u8] {
        &self.data
    }
}

/// A deferred mutation recorded during script dispatch.
#[derive(Debug)]
pub enum CoreCommand {
    World(WorldCommand),
    #[cfg(feature = "managed")]
    Despawn(Entity),
    DespawnRecursive(Entity),
    /// Register delayed-destroy timers for `entity` and its descendants at the
    /// flush barrier, one per node with the same delay, for the managed
    /// `acacia_node_destroy_deferred` path and `ScriptCtx::destroy_delayed`. The
    /// subtree is collected when the command applies, not when it is enqueued,
    /// so children that earlier commands in the same drain attach (a queued node
    /// spawn's hierarchy, a reparent) get timers too.
    DespawnRecursiveDelayed {
        entity: Entity,
        delay_secs: f32,
    },
    SetParent {
        child: Entity,
        parent: Entity,
    },
    RemoveParent(Entity),
    /// Reparent `child` under `parent`, or make it a root when `parent` is
    /// `None`, keeping its world pose: [`reparent_keeping_world_pose`] at the
    /// flush barrier.
    ReparentKeepingWorldPose {
        child: Entity,
        parent: Option<Entity>,
    },
    #[cfg(feature = "managed")]
    InsertComponentById {
        entity: Entity,
        value: DeferredComponentValue,
    },
    #[cfg(feature = "managed")]
    RemoveComponentById {
        entity: Entity,
        component_id: ComponentTypeId,
    },
    #[cfg(feature = "managed")]
    SetComponentEnabled {
        entity: Entity,
        component_id: ComponentTypeId,
        enabled: bool,
    },
    SetActive {
        entity: Entity,
        active: bool,
    },
    /// Deep-clone the `source` prototype's subtree onto the pre-reserved `root`
    /// entity at flush. `root` is reserved (and handed to the caller) before the
    /// command is enqueued, so a script that instantiates a prototype gets a
    /// stable, alive entity id immediately and the clone lands on that exact id
    /// when the queue drains — in order with any sibling structural commands.
    CloneRecursiveInto {
        source: Entity,
        root: Entity,
    },
    #[cfg(all(feature = "managed", feature = "dimension-3d"))]
    SetTransform {
        entity: Entity,
        transform: FfiTransform3D,
    },
    /// Set `entity`'s local pose without its jump contributing object motion,
    /// for the managed `acacia_transform3d_teleport` and
    /// `ScriptCtx::teleport_3d`.
    #[cfg(feature = "dimension-3d")]
    TeleportTransform {
        entity: Entity,
        transform: acacia_ecs::transform3d::Transform3D,
    },
    #[cfg(all(feature = "managed", feature = "dimension-3d"))]
    SetPosition {
        entity: Entity,
        position: [f32; 3],
    },
    #[cfg(all(feature = "managed", feature = "dimension-2d"))]
    SetTransform2D {
        entity: Entity,
        transform: FfiTransform2D,
    },
    /// Set `entity`'s local 2D pose without its jump contributing object motion
    /// or interpolation, for `acacia_transform2d_teleport` and
    /// `ScriptCtx::teleport_2d`.
    #[cfg(feature = "dimension-2d")]
    TeleportTransform2D {
        entity: Entity,
        transform: acacia_ecs::transform2d::Transform2D,
    },
    #[cfg(all(feature = "managed", feature = "dimension-2d"))]
    SetPosition2D {
        entity: Entity,
        position: [f32; 2],
    },
    #[cfg(all(feature = "managed", feature = "dimension-2d"))]
    SetRotation2D {
        entity: Entity,
        rotation: f32,
    },
    #[cfg(feature = "managed")]
    SetName {
        entity: Entity,
        name: String,
    },
    #[cfg(feature = "managed")]
    AddInstanceById {
        entity: Entity,
        value: DeferredComponentValue,
    },
    #[cfg(feature = "managed")]
    RemoveInstanceById {
        entity: Entity,
        component_id: ComponentTypeId,
        extra_index: usize,
    },
}

#[cfg(feature = "std")]
thread_local! {
    static CORE_COMMANDS: RefCell<CoreCommandBuffer> = const { RefCell::new(CoreCommandBuffer::new()) };
}

struct CoreCommandBuffer {
    commands: Vec<CoreCommand>,
    generation: u64,
    abort_epoch: u64,
    deferred_depth: u32,
    world: Option<usize>,
    /// Clone roots a dropping scope could not release. A scope that holds no
    /// handle to the entity allocator leaks the reservation and parks its id
    /// here, because `Drop` can run while a script panic unwinds and a second
    /// panic there aborts the process.
    leaked_reserved_roots: Vec<Entity>,
}

impl CoreCommandBuffer {
    const fn new() -> Self {
        Self {
            commands: Vec::new(),
            generation: 0,
            abort_epoch: 0,
            deferred_depth: 0,
            world: None,
            leaked_reserved_roots: Vec::new(),
        }
    }

    fn clear_owner_if_idle(&mut self) {
        if self.deferred_depth == 0 && self.commands.is_empty() {
            self.world = None;
        }
    }
}

#[cfg(feature = "std")]
fn with_core_commands<R>(f: impl FnOnce(&RefCell<CoreCommandBuffer>) -> R) -> R {
    CORE_COMMANDS.with(f)
}

#[cfg(not(feature = "std"))]
/// With std off the buffer is process-global, not per thread, because the
/// no_std engine runs in one execution context.
static CORE_COMMANDS: acacia_core::__private::sync::Mutex<RefCell<CoreCommandBuffer>> =
    acacia_core::__private::sync::Mutex::new(RefCell::new(CoreCommandBuffer::new()));

#[cfg(not(feature = "std"))]
fn with_core_commands<R>(f: impl FnOnce(&RefCell<CoreCommandBuffer>) -> R) -> R {
    let guard = CORE_COMMANDS.lock();
    f(&guard)
}

impl CoreCommand {
    fn reserved_entities(&self) -> &[Entity] {
        match self {
            Self::World(command) => command.reserved_entities(),
            Self::CloneRecursiveInto { root, .. } => core::slice::from_ref(root),
            _ => &[],
        }
    }
}

/// Validate that a recursive clone can run: no component in the subtree
/// refuses to be copied.
pub fn preflight_recursive_clone(world: &acacia_ecs::World, source: Entity) -> StatusCode {
    if !world.is_alive(source) {
        let error = format!("cannot clone dead source entity {source:?}");
        record_command_failure(StatusCode::EntityDead, error);
        return StatusCode::EntityDead;
    }

    let Some(blocker) = world.recursive_clone_blocker(source) else {
        return StatusCode::Ok;
    };

    let error = format!("cannot clone node: {blocker}");
    record_command_failure(StatusCode::InvalidArgument, error);
    StatusCode::InvalidArgument
}

/// Validate a recursive clone without forming a whole-world reference.
#[doc(hidden)]
pub fn preflight_recursive_clone_cell(world: acacia_ecs::WorldAccess<'_>, source: Entity) -> StatusCode {
    if !world.is_alive(source) {
        let error = format!("cannot clone dead source entity {source:?}");
        record_command_failure(StatusCode::EntityDead, error);
        return StatusCode::EntityDead;
    }

    let Some(blocker) = world.recursive_clone_blocker(source) else {
        return StatusCode::Ok;
    };
    let error = format!("cannot clone node: {blocker}");
    record_command_failure(StatusCode::InvalidArgument, error);
    StatusCode::InvalidArgument
}

/// Returns `true` if structural FFI calls should be deferred.
pub fn is_deferred() -> bool {
    with_core_commands(|buffer| buffer.borrow().deferred_depth != 0)
}

/// Enable deferred mode.
pub fn enter_deferred() {
    enter_deferred_inner(active_world_address());
}

#[cfg(feature = "managed")]
fn active_world_address() -> Option<usize> {
    crate::ffi::world_ptr::current_world_address()
}

#[cfg(not(feature = "managed"))]
fn active_world_address() -> Option<usize> {
    None
}

fn world_address(world: &acacia_ecs::World) -> usize {
    world as *const acacia_ecs::World as usize
}

fn enter_deferred_inner(world: Option<usize>) {
    with_core_commands(|buffer| {
        let mut buffer = buffer.borrow_mut();
        if buffer.deferred_depth == 0 && buffer.commands.is_empty() {
            buffer.world = world;
        } else if let Some(world) = world {
            match buffer.world {
                Some(owner) => assert_eq!(
                    owner, world,
                    "script command deferred scope belongs to a different World"
                ),
                None => buffer.world = Some(world),
            }
        }
        buffer.deferred_depth = buffer
            .deferred_depth
            .checked_add(1)
            .expect("script command deferred depth exhausted");
    });
}

/// Whether deferred mode is active for `world`, rejecting an unbound or
/// cross-world ambient scope.
#[doc(hidden)]
pub fn is_deferred_for(world: &acacia_ecs::World) -> bool {
    let world = world_address(world);
    with_core_commands(|buffer| {
        let mut buffer = buffer.borrow_mut();
        if buffer.deferred_depth == 0 {
            return false;
        }
        match buffer.world {
            Some(owner) => assert_eq!(
                owner, world,
                "script command deferred scope belongs to a different World"
            ),
            None => buffer.world = Some(world),
        }
        true
    })
}

/// Disable deferred mode.
pub fn exit_deferred() {
    with_core_commands(|buffer| {
        let mut buffer = buffer.borrow_mut();
        buffer.deferred_depth = buffer.deferred_depth.saturating_sub(1);
        buffer.clear_owner_if_idle();
    });
}

/// Push a core command into the buffer.
pub fn push_command(cmd: CoreCommand) {
    with_core_commands(|buffer| {
        let mut buffer = buffer.borrow_mut();
        let active_world = active_world_address();
        if buffer.commands.is_empty() && buffer.deferred_depth == 0 {
            buffer.world = active_world;
        } else if let Some(active_world) = active_world {
            assert_eq!(
                buffer.world,
                Some(active_world),
                "script commands belong to a different World"
            );
        }
        buffer.commands.push(cmd);
    });
}

/// Take all buffered core commands, leaving the buffer empty.
pub fn take_commands() -> Vec<CoreCommand> {
    with_core_commands(|buffer| {
        let mut buffer = buffer.borrow_mut();
        buffer.generation = buffer.generation.wrapping_add(1);
        let mut drained = Vec::with_capacity(buffer.commands.len());
        drained.append(&mut buffer.commands);
        buffer.clear_owner_if_idle();
        drained
    })
}

/// Take all commands after verifying that they belong to `world`.
#[doc(hidden)]
pub fn take_commands_for(world: &acacia_ecs::World) -> Vec<CoreCommand> {
    let world = world_address(world);
    with_core_commands(|buffer| {
        let mut buffer = buffer.borrow_mut();
        if !buffer.commands.is_empty() {
            match buffer.world {
                Some(owner) => {
                    assert_eq!(owner, world, "script commands belong to a different World")
                }
                None => buffer.world = Some(world),
            }
        }
        buffer.generation = buffer.generation.wrapping_add(1);
        let mut drained = Vec::with_capacity(buffer.commands.len());
        drained.append(&mut buffer.commands);
        buffer.clear_owner_if_idle();
        drained
    })
}

/// The dimension of a node root reserved by a queued spawn in this world.
pub fn pending_node_dimension(world: &acacia_ecs::World, entity: Entity) -> Option<u8> {
    if !world.is_reserved_entity(entity) {
        return None;
    }
    with_core_commands(|buffer| {
        let buffer = buffer.borrow();
        if buffer.world != Some(world_address(world)) {
            return None;
        }
        buffer.commands.iter().find_map(|command| match command {
            CoreCommand::World(command) => command.node_dimension(entity),
            _ => None,
        })
    })
}

/// Whether `entity` is a node root reserved by a queued spawn in this world.
/// It is alive but has no components, hierarchy, node marker or id until the
/// flush applies the spawn.
pub fn is_pending_node_root(world: &acacia_ecs::World, entity: Entity) -> bool {
    pending_node_dimension(world, entity).is_some()
}

/// Discard every buffered core command without a world to release their
/// entity reservations through: those reservations leak and are recorded for
/// [`take_leaked_reserved_roots`].
pub fn clear_commands() {
    discard_commands(None, false);
}

/// Abort the active core-command transaction and invalidate its live scopes.
/// Reservations of discarded commands are released when the buffer belongs to
/// `world`, and otherwise leak and are recorded.
#[doc(hidden)]
pub fn abort_core_commands(world: &mut acacia_ecs::World) {
    discard_commands(Some(world), true);
}

fn discard_commands(world: Option<&mut acacia_ecs::World>, abort: bool) {
    let (owner, discarded) = with_core_commands(|buffer| {
        let mut buffer = buffer.borrow_mut();
        buffer.generation = buffer.generation.wrapping_add(1);
        if abort {
            buffer.abort_epoch = buffer.abort_epoch.wrapping_add(1);
        }
        let owner = buffer.world;
        let discarded = core::mem::take(&mut buffer.commands);
        buffer.clear_owner_if_idle();
        (owner, discarded)
    });
    let mut world = world.filter(|world| owner == Some(world_address(world)));
    for command in discarded {
        for &entity in command.reserved_entities() {
            if let Some(world) = world.as_deref_mut() {
                world.release_reserved_entity(entity);
            } else {
                with_core_commands(|buffer| {
                    buffer.borrow_mut().leaked_reserved_roots.push(entity);
                });
            }
        }
    }
}

/// Take the reserved clone roots leaked by dropped scopes since the last call.
///
/// A deferred scope entered without write access cannot release a reservation
/// its rollback discards, and its `Drop` may be running inside an unwind, where
/// a panic aborts the process. It leaks the entity id and records it here so a
/// host can report the loss: one unreachable index is far cheaper than losing
/// the editor.
#[doc(hidden)]
pub fn take_leaked_reserved_roots() -> Vec<Entity> {
    with_core_commands(|buffer| core::mem::take(&mut buffer.borrow_mut().leaked_reserved_roots))
}

/// Push a domain-specific deferred world mutation that does not belong in
/// [`CoreCommand`]. This is used by crates that cannot depend on
/// `acacia-scripting-ffi`'s domain command enum.
pub fn push_world_command(command: impl FnOnce(&mut acacia_ecs::World) + Send + Sync + 'static) {
    push_reserved_world_command(Vec::new(), move |world| {
        command(world);
        StatusCode::Ok
    });
}

/// Enqueue a world mutation owning unused entity reservations. Rollback and
/// failed execution release reservations that the mutation has not materialized.
pub fn push_reserved_world_command(
    entities: Vec<Entity>,
    command: impl FnOnce(&mut acacia_ecs::World) -> StatusCode + Send + Sync + 'static,
) {
    push_command(CoreCommand::World(WorldCommand::new(entities, command)));
}

/// Flush all buffered core commands.
/// Reparent `child` under `parent`, or make it a root when `parent` is
/// `None`, so that its world pose stays where it was.
///
/// Transforms propagate first, so the pose read is the one every command
/// ahead of this one left. A general node has no pose and reparents plainly;
/// under a parent with no world pose of the child's dimension (a general
/// parent, or none) the world pose becomes the local pose. An edge the
/// hierarchy or the node kinds forbid wires nothing and answers
/// [`StatusCode::InvalidArgument`] or [`StatusCode::DimensionMismatch`].
pub fn reparent_keeping_world_pose(world: &mut acacia_ecs::World, child: Entity, parent: Option<Entity>) -> StatusCode {
    if !world.is_alive(child) {
        crate::error_buffer::set_last_error("cannot reparent a dead entity");
        return StatusCode::EntityDead;
    }
    if let Some(parent) = parent {
        if world.validate_parent_assignment(child, parent).is_err() {
            crate::error_buffer::set_last_error("the new parent would make the hierarchy invalid");
            return StatusCode::InvalidArgument;
        }
        if !acacia_script_fields::node_guard::edge_allowed(world, child, parent) {
            crate::error_buffer::set_last_error("the new parent has an incompatible dimension");
            return StatusCode::DimensionMismatch;
        }
    }
    #[cfg(feature = "dimension-2d")]
    let pose_2d = {
        use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
        world.propagate_transforms_2d();
        world
            .get_component::<Transform2D>(child)
            .and(world.get_component::<WorldTransform2D>(child).map(|pose| *pose))
    };
    #[cfg(feature = "dimension-3d")]
    let pose_3d = {
        use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
        world.propagate_transforms_3d();
        world
            .get_component::<Transform3D>(child)
            .and(world.get_component::<WorldTransform3D>(child).map(|pose| *pose))
    };
    match parent {
        Some(parent) => world.set_parent(child, parent),
        None => world.remove_parent(child),
    }
    #[cfg(feature = "dimension-2d")]
    if let Some(pose) = pose_2d {
        use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
        let parent_pose = parent
            .and_then(|parent| world.get_component::<WorldTransform2D>(parent).map(|pose| *pose))
            .unwrap_or_else(WorldTransform2D::identity);
        if let Some(mut local) = world.get_component_mut::<Transform2D>(child) {
            local.set_world_pose(&parent_pose, &pose);
        }
        world.propagate_transforms_2d();
    }
    #[cfg(feature = "dimension-3d")]
    if let Some(pose) = pose_3d {
        use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
        let parent_pose = parent
            .and_then(|parent| world.get_component::<WorldTransform3D>(parent).map(|pose| *pose))
            .unwrap_or_else(WorldTransform3D::identity);
        if let Some(mut local) = world.get_component_mut::<Transform3D>(child) {
            local.set_world_pose(&parent_pose, &pose);
        }
        world.propagate_transforms_3d();
    }
    StatusCode::Ok
}

/// The status a refused teleport answers, with its message in the last error.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) fn teleport_status(result: Result<(), acacia_ecs::TransformTeleportError>) -> StatusCode {
    match result {
        Ok(()) => StatusCode::Ok,
        Err(error) => {
            crate::error_buffer::set_last_error(error.message());
            match error {
                acacia_ecs::TransformTeleportError::EntityDead => StatusCode::EntityDead,
                acacia_ecs::TransformTeleportError::RenderSnapshotInUse => StatusCode::NotReady,
            }
        }
    }
}

pub fn flush_core_commands(world: &mut acacia_ecs::World) -> StatusCode {
    let commands = take_commands_for(world);
    apply_core_commands(world, commands)
}

#[cfg(all(test, feature = "managed"))]
#[path = "tests/script_commands/mod.rs"]
mod tests;

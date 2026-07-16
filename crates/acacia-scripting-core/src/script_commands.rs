use std::cell::{Cell, RefCell};

use crate::types::{FfiTransform2D, FfiTransform3D};
use acacia_core::{ComponentTypeId, Entity};

#[path = "script_commands/overlays.rs"]
mod overlays;
pub use overlays::*;
#[path = "script_commands/apply.rs"]
mod apply;
pub use apply::apply_core_commands;

/// A deferred command recorded during script dispatch (core ECS operations only).
#[derive(Debug)]
pub enum CoreCommand {
    Despawn(Entity),
    DespawnRecursive(Entity),
    /// Register a delayed-destroy timer for `entity` at the flush barrier,
    /// mirroring the ECS `DespawnDelayedCommand` and the managed
    /// `acacia_node_destroy_deferred` path. A declared-access script schedules a
    /// positive-delay destroy through this: it captures the subtree at call time
    /// (a gated `read(Children)` scan) and enqueues one command per node, so each
    /// fires as its own timer counts down - identical end-state to the exclusive
    /// arm, which registers the same per-node timers immediately.
    DespawnDelayed {
        entity: Entity,
        delay_secs: f32,
    },
    SetParent {
        child: Entity,
        parent: Entity,
    },
    RemoveParent(Entity),
    InsertComponentById {
        entity: Entity,
        component_id: ComponentTypeId,
        data: Vec<u8>,
    },
    RemoveComponentById {
        entity: Entity,
        component_id: ComponentTypeId,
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
    SetTransform {
        entity: Entity,
        transform: FfiTransform3D,
    },
    SetPosition {
        entity: Entity,
        position: [f32; 3],
    },
    SetTransform2D {
        entity: Entity,
        transform: FfiTransform2D,
    },
    SetPosition2D {
        entity: Entity,
        position: [f32; 2],
    },
    SetRotation2D {
        entity: Entity,
        rotation: f32,
    },
    SetCamera2D {
        entity: Entity,
        camera: PendingCamera2D,
    },
    SetName {
        entity: Entity,
        name: String,
    },
    AddInstanceById {
        entity: Entity,
        component_id: ComponentTypeId,
        data: Vec<u8>,
    },
    RemoveInstanceById {
        entity: Entity,
        component_id: ComponentTypeId,
        extra_index: usize,
    },
}

thread_local! {
    static DEFERRED_DEPTH: Cell<u32> = const { Cell::new(0) };
    static COMMANDS: RefCell<Vec<CoreCommand>> = const { RefCell::new(Vec::new()) };
    static WORLD_COMMANDS: RefCell<Vec<WorldCommand>> = const { RefCell::new(Vec::new()) };
}

pub type WorldCommand = Box<dyn FnOnce(&mut acacia_ecs::World)>;

/// Returns `true` if structural FFI calls should be deferred.
pub fn is_deferred() -> bool {
    DEFERRED_DEPTH.with(|depth| depth.get() != 0)
}

/// Enable deferred mode.
pub fn enter_deferred() {
    DEFERRED_DEPTH.with(|depth| {
        depth.set(
            depth
                .get()
                .checked_add(1)
                .expect("script command deferred depth exhausted"),
        );
    });
}

/// Disable deferred mode.
pub fn exit_deferred() {
    DEFERRED_DEPTH.with(|depth| depth.set(depth.get().saturating_sub(1)));
}

/// Push a core command into the buffer.
pub fn push_command(cmd: CoreCommand) {
    COMMANDS.with(|c| c.borrow_mut().push(cmd));
}

/// Take all buffered core commands, leaving the buffer empty.
pub fn take_commands() -> Vec<CoreCommand> {
    COMMANDS.with(|c| {
        let mut commands = c.borrow_mut();
        let mut drained = Vec::with_capacity(commands.len());
        drained.extend(commands.drain(..));
        drained
    })
}

pub fn clear_commands() {
    COMMANDS.with(|commands| commands.borrow_mut().clear());
}

/// Push a domain-specific deferred world mutation that does not belong in
/// [`CoreCommand`]. This is used by crates that cannot depend on
/// `acacia-scripting-ffi`'s domain command enum.
pub fn push_world_command(command: impl FnOnce(&mut acacia_ecs::World) + 'static) {
    WORLD_COMMANDS.with(|c| c.borrow_mut().push(Box::new(command)));
}

/// Take all buffered domain-specific world commands, leaving the buffer empty.
pub fn take_world_commands() -> Vec<WorldCommand> {
    WORLD_COMMANDS.with(|c| {
        let mut commands = c.borrow_mut();
        let mut drained = Vec::with_capacity(commands.len());
        drained.extend(commands.drain(..));
        drained
    })
}

/// Drop all buffered domain-specific world commands without applying them.
pub fn clear_world_commands() {
    WORLD_COMMANDS.with(|c| c.borrow_mut().clear());
}

/// Flush all buffered core commands.
pub fn flush_core_commands(world: &mut acacia_ecs::World) {
    let commands = take_commands();
    apply_core_commands(world, commands);
}

/// Flush all buffered domain-specific world commands.
pub fn flush_world_commands(world: &mut acacia_ecs::World) {
    for command in take_world_commands() {
        command(world);
    }
}

#[cfg(test)]
#[path = "script_commands/tests.rs"]
mod tests;

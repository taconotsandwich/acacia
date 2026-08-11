use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::rc::Rc;

#[cfg(all(feature = "managed", feature = "dimension-2d"))]
use crate::types::FfiTransform2D;
#[cfg(all(feature = "managed", feature = "dimension-3d"))]
use crate::types::FfiTransform3D;
#[cfg(feature = "managed")]
use acacia_core::ComponentTypeId;
use acacia_core::Entity;

use crate::error_buffer::set_last_error;
use crate::status::StatusCode;

#[cfg(feature = "managed")]
#[path = "script_commands/overlays.rs"]
mod overlays;
#[cfg(feature = "managed")]
pub use overlays::*;
#[path = "script_commands/apply.rs"]
mod apply;
pub use apply::apply_core_commands;

/// An owned, type-erased component value whose validity was established at an
/// unsafe boundary before deferred insertion.
#[cfg(feature = "managed")]
#[doc(hidden)]
#[derive(Debug)]
pub struct DeferredComponentValue {
    component_id: ComponentTypeId,
    data: Vec<u8>,
}

#[cfg(feature = "managed")]
impl DeferredComponentValue {
    /// # Safety
    ///
    /// `data` must contain the complete, valid representation registered for
    /// `component_id`. That representation must be `Send + Sync + 'static`,
    /// ownership must already be relinquished by its source, and no other owned
    /// value may alias it.
    pub(crate) unsafe fn new(component_id: ComponentTypeId, data: Vec<u8>) -> Self {
        Self { component_id, data }
    }

    pub(crate) fn component_id(&self) -> ComponentTypeId {
        self.component_id
    }

    pub(crate) fn data(&self) -> &[u8] {
        &self.data
    }
}

/// A deferred command recorded during script dispatch (core ECS operations only).
#[derive(Debug)]
pub enum CoreCommand {
    #[cfg(feature = "managed")]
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
    #[cfg(feature = "managed")]
    RemoveParent(Entity),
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
    #[cfg(all(feature = "managed", feature = "dimension-2d"))]
    SetCamera2D {
        entity: Entity,
        camera: PendingCamera2D,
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

thread_local! {
    static DEFERRED_DEPTH: Cell<u32> = const { Cell::new(0) };
    static COMMANDS: RefCell<Vec<CoreCommand>> = const { RefCell::new(Vec::new()) };
    static COMMAND_STATUS_SCOPES: RefCell<Vec<CapturedCommandStatus>> = const { RefCell::new(Vec::new()) };
    #[cfg(feature = "managed")]
    static WORLD_COMMANDS: RefCell<Vec<WorldCommand>> = const { RefCell::new(Vec::new()) };
}

#[cfg(feature = "managed")]
pub type WorldCommand = Box<dyn FnOnce(&mut acacia_ecs::World)>;

struct CapturedCommandStatus {
    status: StatusCode,
    error: Option<String>,
}

/// Collect deferred command failures for an enclosing status-returning call.
#[doc(hidden)]
pub struct CommandStatusScope {
    active: bool,
    _not_send: PhantomData<Rc<()>>,
}

impl CommandStatusScope {
    pub fn enter() -> Self {
        COMMAND_STATUS_SCOPES.with(|scopes| {
            scopes.borrow_mut().push(CapturedCommandStatus {
                status: StatusCode::Ok,
                error: None,
            });
        });
        Self {
            active: true,
            _not_send: PhantomData,
        }
    }

    pub fn capture(operation: impl FnOnce() -> StatusCode) -> StatusCode {
        let scope = Self::enter();
        scope.finish(operation())
    }

    pub fn finish(mut self, status: StatusCode) -> StatusCode {
        self.active = false;
        let captured = COMMAND_STATUS_SCOPES.with(|scopes| {
            scopes
                .borrow_mut()
                .pop()
                .expect("command status scope stack underflow")
        });
        if status == StatusCode::Ok {
            if let Some(error) = captured.error {
                set_last_error(&error);
            }
            captured.status
        } else {
            status
        }
    }
}

impl Drop for CommandStatusScope {
    fn drop(&mut self) {
        if self.active {
            let popped = COMMAND_STATUS_SCOPES.with(|scopes| scopes.borrow_mut().pop());
            debug_assert!(popped.is_some(), "command status scope stack underflow");
        }
    }
}

fn record_command_failure(status: StatusCode, error: String) {
    COMMAND_STATUS_SCOPES.with(|scopes| {
        let mut scopes = scopes.borrow_mut();
        match scopes.last_mut() {
            None => set_last_error(&error),
            Some(captured) if captured.status == StatusCode::Ok => {
                set_last_error(&error);
                captured.status = status;
                captured.error = Some(error);
            }
            Some(_) => {}
        }
    });
}

/// Validate that a recursive clone can run without missing component clone glue.
pub fn preflight_recursive_clone(world: &acacia_ecs::World, source: Entity) -> StatusCode {
    if !world.is_alive(source) {
        let error = format!("cannot clone dead source entity {source:?}");
        record_command_failure(StatusCode::EntityDead, error);
        return StatusCode::EntityDead;
    }

    let Some(blocker) = world.recursive_clone_blocker(source) else {
        return StatusCode::Ok;
    };

    let error = format!(
        "cannot clone component '{}' on entity {:?} without clone glue; register it with World::register_clonable_component",
        blocker.component_name, blocker.entity
    );
    record_command_failure(StatusCode::InvalidArgument, error);
    StatusCode::InvalidArgument
}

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
#[cfg(feature = "managed")]
pub fn push_world_command(command: impl FnOnce(&mut acacia_ecs::World) + 'static) {
    WORLD_COMMANDS.with(|c| c.borrow_mut().push(Box::new(command)));
}

/// Take all buffered domain-specific world commands, leaving the buffer empty.
#[cfg(feature = "managed")]
pub fn take_world_commands() -> Vec<WorldCommand> {
    WORLD_COMMANDS.with(|c| {
        let mut commands = c.borrow_mut();
        let mut drained = Vec::with_capacity(commands.len());
        drained.extend(commands.drain(..));
        drained
    })
}

/// Drop all buffered domain-specific world commands without applying them.
#[cfg(feature = "managed")]
pub fn clear_world_commands() {
    WORLD_COMMANDS.with(|c| c.borrow_mut().clear());
}

/// Flush all buffered core commands.
pub fn flush_core_commands(world: &mut acacia_ecs::World) -> StatusCode {
    let commands = take_commands();
    apply_core_commands(world, commands)
}

/// Flush all buffered domain-specific world commands.
#[cfg(feature = "managed")]
pub fn flush_world_commands(world: &mut acacia_ecs::World) {
    for command in take_world_commands() {
        command(world);
    }
}

#[cfg(all(test, feature = "managed"))]
#[path = "script_commands/tests.rs"]
mod tests;

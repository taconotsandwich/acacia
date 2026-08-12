use std::cell::RefCell;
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
    static CORE_COMMANDS: RefCell<CoreCommandBuffer> = const { RefCell::new(CoreCommandBuffer::new()) };
    static COMMAND_STATUS_SCOPES: RefCell<Vec<CapturedCommandStatus>> = const { RefCell::new(Vec::new()) };
    #[cfg(feature = "managed")]
    static WORLD_COMMANDS: RefCell<Vec<WorldCommand>> = const { RefCell::new(Vec::new()) };
}

struct CoreCommandBuffer {
    commands: Vec<CoreCommand>,
    generation: u64,
    abort_epoch: u64,
    deferred_depth: u32,
    world: Option<usize>,
}

impl CoreCommandBuffer {
    const fn new() -> Self {
        Self {
            commands: Vec::new(),
            generation: 0,
            abort_epoch: 0,
            deferred_depth: 0,
            world: None,
        }
    }

    fn validate(&self, checkpoint: &CoreCommandCheckpoint) {
        assert_eq!(
            self.generation, checkpoint.generation,
            "core command buffer was drained while a scope was live"
        );
        assert!(
            self.commands.len() >= checkpoint.len,
            "core command buffer was truncated before a live scope checkpoint"
        );
        assert!(
            self.deferred_depth == checkpoint.depth,
            "core command deferred scope exited out of order"
        );
    }

    fn was_aborted(&self, checkpoint: &CoreCommandCheckpoint) -> bool {
        self.abort_epoch != checkpoint.abort_epoch
    }

    fn clear_owner_if_idle(&mut self) {
        if self.deferred_depth == 0 && self.commands.is_empty() {
            self.world = None;
        }
    }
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

/// Validate a recursive clone without forming a whole-world reference.
///
/// # Safety
///
/// `world` must wrap a live, structurally stable world for the call.
#[doc(hidden)]
pub unsafe fn preflight_recursive_clone_cell(
    world: acacia_ecs::UnsafeWorldCell<'_>,
    source: Entity,
) -> StatusCode {
    if !unsafe { world.is_alive(source) } {
        let error = format!("cannot clone dead source entity {source:?}");
        record_command_failure(StatusCode::EntityDead, error);
        return StatusCode::EntityDead;
    }

    let Some(blocker) = (unsafe { world.recursive_clone_blocker(source) }) else {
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
    CORE_COMMANDS.with(|buffer| buffer.borrow().deferred_depth != 0)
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

/// Enable deferred mode for one concrete world.
#[doc(hidden)]
pub fn enter_deferred_for(world: *mut acacia_ecs::World) {
    enter_deferred_inner(Some(world as usize));
}

fn enter_deferred_inner(world: Option<usize>) {
    CORE_COMMANDS.with(|buffer| {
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
pub fn is_deferred_for(world: *mut acacia_ecs::World) -> bool {
    CORE_COMMANDS.with(|buffer| {
        let mut buffer = buffer.borrow_mut();
        if buffer.deferred_depth == 0 {
            return false;
        }
        match buffer.world {
            Some(owner) => assert_eq!(
                owner, world as usize,
                "script command deferred scope belongs to a different World"
            ),
            None => buffer.world = Some(world as usize),
        }
        true
    })
}

/// Disable deferred mode.
pub fn exit_deferred() {
    CORE_COMMANDS.with(|buffer| {
        let mut buffer = buffer.borrow_mut();
        buffer.deferred_depth = buffer.deferred_depth.saturating_sub(1);
        buffer.clear_owner_if_idle();
    });
}

/// Push a core command into the buffer.
pub fn push_command(cmd: CoreCommand) {
    CORE_COMMANDS.with(|buffer| {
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

/// A validated position in the current thread's core-command buffer.
struct CoreCommandCheckpoint {
    len: usize,
    generation: u64,
    abort_epoch: u64,
    depth: u32,
    _not_send: PhantomData<Rc<()>>,
}

/// Capture the current end of the core-command buffer.
fn core_command_checkpoint() -> CoreCommandCheckpoint {
    CORE_COMMANDS.with(|buffer| {
        let buffer = buffer.borrow();
        assert!(
            buffer.deferred_depth > 0,
            "core command checkpoint requires a deferred scope"
        );
        CoreCommandCheckpoint {
            len: buffer.commands.len(),
            generation: buffer.generation,
            abort_epoch: buffer.abort_epoch,
            depth: buffer.deferred_depth,
            _not_send: PhantomData,
        }
    })
}

/// Validate and commit a live command checkpoint.
fn commit_core_commands(checkpoint: &CoreCommandCheckpoint) {
    CORE_COMMANDS.with(|buffer| {
        let buffer = buffer.borrow();
        if !buffer.was_aborted(checkpoint) {
            buffer.validate(checkpoint);
        }
    });
}

/// Drain commands appended after `checkpoint`, preserving any outer prefix.
fn take_core_commands_after(checkpoint: &CoreCommandCheckpoint) -> Vec<CoreCommand> {
    CORE_COMMANDS.with(|buffer| {
        let mut buffer = buffer.borrow_mut();
        if buffer.was_aborted(checkpoint) {
            return Vec::new();
        }
        buffer.validate(checkpoint);
        buffer.commands.split_off(checkpoint.len)
    })
}

/// Discard and return commands appended after `checkpoint`.
fn rollback_core_commands(checkpoint: &CoreCommandCheckpoint) -> Vec<CoreCommand> {
    take_core_commands_after(checkpoint)
}

/// A world-bound deferred-command transaction.
///
/// Commands are retained only after [`commit`](Self::commit). Dropping an
/// uncommitted scope truncates its suffix while preserving an outer scope's
/// prefix and releases entity roots reserved by discarded recursive clones.
#[doc(hidden)]
pub struct DeferredCommandScope {
    world: *mut acacia_ecs::World,
    checkpoint: CoreCommandCheckpoint,
    committed: bool,
    _not_send: PhantomData<Rc<()>>,
}

impl DeferredCommandScope {
    /// # Safety
    ///
    /// `world` must remain live until the scope drops. If rollback encounters a
    /// reserved clone root, the caller must have exclusive access to the entity
    /// allocator; declared parallel script nodes cannot enqueue such roots.
    pub unsafe fn enter_raw(world: *mut acacia_ecs::World) -> Self {
        assert!(!world.is_null(), "deferred command scope requires a World");
        enter_deferred_for(world);
        Self {
            world,
            checkpoint: core_command_checkpoint(),
            committed: false,
            _not_send: PhantomData,
        }
    }

    pub fn commit(mut self) {
        commit_core_commands(&self.checkpoint);
        self.committed = true;
    }

    pub fn commit_and_take(mut self) -> Vec<CoreCommand> {
        let commands = take_core_commands_after(&self.checkpoint);
        commit_core_commands(&self.checkpoint);
        self.committed = true;
        commands
    }

    pub fn take_pending(&mut self) -> Vec<CoreCommand> {
        take_core_commands_after(&self.checkpoint)
    }
}

impl Drop for DeferredCommandScope {
    fn drop(&mut self) {
        if !self.committed {
            for command in rollback_core_commands(&self.checkpoint) {
                if let CoreCommand::CloneRecursiveInto { root, .. } = command {
                    // SAFETY: the scope is bound to the world that reserved the
                    // root, and the command has not materialized it yet.
                    unsafe {
                        (*self.world).release_reserved_entity(root);
                    }
                }
            }
        }
        exit_deferred();
    }
}

/// Take all buffered core commands, leaving the buffer empty.
pub fn take_commands() -> Vec<CoreCommand> {
    CORE_COMMANDS.with(|buffer| {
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
pub fn take_commands_for(world: *mut acacia_ecs::World) -> Vec<CoreCommand> {
    CORE_COMMANDS.with(|buffer| {
        let mut buffer = buffer.borrow_mut();
        if !buffer.commands.is_empty() {
            match buffer.world {
                Some(owner) => assert_eq!(
                    owner, world as usize,
                    "script commands belong to a different World"
                ),
                None => buffer.world = Some(world as usize),
            }
        }
        buffer.generation = buffer.generation.wrapping_add(1);
        let mut drained = Vec::with_capacity(buffer.commands.len());
        drained.append(&mut buffer.commands);
        buffer.clear_owner_if_idle();
        drained
    })
}

pub fn clear_commands() {
    CORE_COMMANDS.with(|buffer| {
        let mut buffer = buffer.borrow_mut();
        buffer.generation = buffer.generation.wrapping_add(1);
        buffer.commands.clear();
        buffer.clear_owner_if_idle();
    });
}

/// Abort the active core-command transaction and invalidate its live scopes.
#[doc(hidden)]
pub fn abort_core_commands() {
    CORE_COMMANDS.with(|buffer| {
        let mut buffer = buffer.borrow_mut();
        buffer.generation = buffer.generation.wrapping_add(1);
        buffer.abort_epoch = buffer.abort_epoch.wrapping_add(1);
        let world = buffer
            .world
            .map(|address| address as *mut acacia_ecs::World);
        let mut discarded = Vec::with_capacity(buffer.commands.len());
        discarded.append(&mut buffer.commands);
        buffer.clear_owner_if_idle();
        drop(buffer);

        if let Some(world) = world {
            for command in discarded {
                if let CoreCommand::CloneRecursiveInto { root, .. } = command {
                    // SAFETY: deferred commands are bound to this live world,
                    // and an unmaterialized clone root has no component storage.
                    unsafe {
                        (*world).release_reserved_entity(root);
                    }
                }
            }
        }
    });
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
    let commands = take_commands_for(world as *mut acacia_ecs::World);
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

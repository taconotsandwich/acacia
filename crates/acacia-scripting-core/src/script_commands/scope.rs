use alloc::rc::Rc;
use alloc::vec::Vec;
use core::marker::PhantomData;

use acacia_core::Entity;

use super::{
    enter_deferred_for, enter_deferred_inner, exit_deferred, with_core_commands, CoreCommand,
    CoreCommandBuffer,
};

// Checkpoint validation lives beside the checkpoint it reads.
impl CoreCommandBuffer {
    /// The reason `checkpoint` no longer describes this buffer, if any.
    fn checkpoint_violation(&self, checkpoint: &CoreCommandCheckpoint) -> Option<&'static str> {
        if self.generation != checkpoint.generation {
            return Some("core command buffer was drained while a scope was live");
        }
        if self.commands.len() < checkpoint.len {
            return Some("core command buffer was truncated before a live scope checkpoint");
        }
        if self.deferred_depth != checkpoint.depth {
            return Some("core command deferred scope exited out of order");
        }
        None
    }

    /// Assert the checkpoint from a path that may panic. The rollback a scope
    /// runs while it drops may not; it uses `checkpoint_violation` directly.
    fn validate(&self, checkpoint: &CoreCommandCheckpoint) {
        if let Some(violation) = self.checkpoint_violation(checkpoint) {
            panic!("{violation}");
        }
    }

    fn was_aborted(&self, checkpoint: &CoreCommandCheckpoint) -> bool {
        self.abort_epoch != checkpoint.abort_epoch
    }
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
    with_core_commands(|buffer| {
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
    with_core_commands(|buffer| {
        let buffer = buffer.borrow();
        if !buffer.was_aborted(checkpoint) {
            buffer.validate(checkpoint);
        }
    });
}

/// Drain commands appended after `checkpoint`, preserving any outer prefix.
fn take_core_commands_after(checkpoint: &CoreCommandCheckpoint) -> Vec<CoreCommand> {
    with_core_commands(|buffer| {
        let mut buffer = buffer.borrow_mut();
        if buffer.was_aborted(checkpoint) {
            return Vec::new();
        }
        buffer.validate(checkpoint);
        buffer.commands.split_off(checkpoint.len)
    })
}

/// Discard and return commands appended after `checkpoint`, for a scope that is
/// dropping.
///
/// Every caller runs from a `Drop`, which can run while a script panic unwinds,
/// and a panic raised during unwind aborts the process. A checkpoint the buffer
/// no longer matches is therefore reported and its suffix left alone, never
/// asserted.
fn rollback_core_commands(checkpoint: &CoreCommandCheckpoint) -> Vec<CoreCommand> {
    let (commands, violation) = with_core_commands(|buffer| {
        let mut buffer = buffer.borrow_mut();
        if buffer.was_aborted(checkpoint) {
            return (Vec::new(), None);
        }
        match buffer.checkpoint_violation(checkpoint) {
            Some(violation) => (Vec::new(), Some(violation)),
            None => (buffer.commands.split_off(checkpoint.len), None),
        }
    });
    if let Some(violation) = violation {
        report_drop_violation(violation);
    }
    commands
}

/// Report an invariant a dropping scope cannot enforce.
fn report_drop_violation(reason: &str) {
    #[cfg(feature = "managed")]
    tracing::error!("{}", reason);
    #[cfg(not(feature = "managed"))]
    let _ = reason;
}

/// Give up on a reserved clone root the dropping scope cannot release.
///
/// A scope entered without write access holds no handle that may touch the
/// entity allocator, so the reservation stays alive for the rest of the world's
/// life. The id is recorded for `take_leaked_reserved_roots`: leaking one entity
/// index beats the process abort a panic inside `Drop` during unwind would
/// cause.
fn leak_reserved_root(root: Entity) {
    #[cfg(feature = "managed")]
    tracing::error!(
        "deferred scope entered without write access leaked reserved clone root {:?}",
        root
    );
    with_core_commands(|buffer| buffer.borrow_mut().leaked_reserved_roots.push(root));
}

/// A world-bound deferred-command transaction.
///
/// Commands are retained only after [`commit`](Self::commit). Dropping an
/// uncommitted scope truncates its suffix while preserving an outer scope's
/// prefix and releases entity roots reserved by discarded recursive clones. A
/// scope with no world to release through leaks those roots and records them
/// instead of panicking, because this drop can run while a script unwinds.
#[doc(hidden)]
pub struct DeferredCommandScope {
    world: Option<*mut acacia_ecs::World>,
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
            world: Some(world),
            checkpoint: core_command_checkpoint(),
            committed: false,
            _not_send: PhantomData,
        }
    }

    pub fn enter_without_write_access(world: &acacia_ecs::World) -> Self {
        Self::enter_without_write_access_at(world as *const acacia_ecs::World as usize)
    }

    #[doc(hidden)]
    pub fn enter_without_write_access_cell(world: acacia_ecs::WorldAccess<'_>) -> Self {
        Self::enter_without_write_access_at(world.world_ptr() as usize)
    }

    fn enter_without_write_access_at(world: usize) -> Self {
        enter_deferred_inner(Some(world));
        Self {
            world: None,
            checkpoint: core_command_checkpoint(),
            committed: false,
            _not_send: PhantomData,
        }
    }

    pub fn commit(mut self) {
        self.mark_committed();
    }

    pub fn commit_and_take(mut self) -> Vec<CoreCommand> {
        let commands = take_core_commands_after(&self.checkpoint);
        self.mark_committed();
        commands
    }

    pub fn take_pending(&mut self) -> Vec<CoreCommand> {
        take_core_commands_after(&self.checkpoint)
    }

    fn mark_committed(&mut self) {
        commit_core_commands(&self.checkpoint);
        self.committed = true;
    }
}

impl Drop for DeferredCommandScope {
    fn drop(&mut self) {
        if !self.committed {
            for command in rollback_core_commands(&self.checkpoint) {
                if let CoreCommand::CloneRecursiveInto { root, .. } = command {
                    match self.world {
                        Some(world) => {
                            // SAFETY: the scope is bound to the world that reserved the
                            // root, and the command has not materialized it yet.
                            unsafe {
                                (*world).release_reserved_entity(root);
                            }
                        }
                        // No handle to release through, and this drop may be
                        // unwinding a script panic: leak the reservation.
                        None => leak_reserved_root(root),
                    }
                }
            }
        }
        exit_deferred();
    }
}

/// A deferred-command transaction that owns the caller's exclusive world
/// access.
///
/// The exclusive dispatch passes (attach, despawn teardown, the stage runners)
/// buffer commands over a whole pass while they keep mutating the world between
/// callbacks. This scope takes their `&mut World` for its whole life and lends
/// it back through [`world`](Self::world), so every use of the world while the
/// transaction is open is a reborrow of the one reference the rollback also
/// uses: dropping the scope uncommitted releases the clone roots its discarded
/// commands reserved through that reference, and no pointer outlives the borrow
/// it came from. The command window itself is a [`DeferredCommandScope`]
/// entered through a shared [`WorldAccess`](acacia_ecs::WorldAccess) formed
/// from the same reference.
#[doc(hidden)]
pub struct DeferredWorldScope<'w> {
    world: &'w mut acacia_ecs::World,
    scope: DeferredCommandScope,
}

impl<'w> DeferredWorldScope<'w> {
    /// Open a deferred window over `world`, owning it until the scope commits
    /// or drops.
    pub fn enter(world: &'w mut acacia_ecs::World) -> Self {
        let scope = DeferredCommandScope::enter_without_write_access_cell(
            acacia_ecs::WorldAccess::from_shared(&*world),
        );
        Self { world, scope }
    }

    /// The owned world, reborrowed for one use.
    pub fn world(&mut self) -> &mut acacia_ecs::World {
        &mut *self.world
    }

    /// Retain the commands buffered since the scope was entered.
    pub fn commit(mut self) {
        self.scope.mark_committed();
    }
}

impl Drop for DeferredWorldScope<'_> {
    fn drop(&mut self) {
        if self.scope.committed {
            return;
        }
        // Discard the suffix through the owned reference; the inner scope's own
        // rollback then finds nothing left to release. This runs while a script
        // panic unwinds, so it takes the rollback that reports rather than
        // asserts a violated checkpoint.
        for command in rollback_core_commands(&self.scope.checkpoint) {
            if let CoreCommand::CloneRecursiveInto { root, .. } = command {
                self.world.release_reserved_entity(root);
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/script_commands/scope/mod.rs"]
mod tests;

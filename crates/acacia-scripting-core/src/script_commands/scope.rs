use alloc::rc::Rc;
use alloc::vec::Vec;
use core::marker::PhantomData;

use super::{
    enter_deferred_for, enter_deferred_inner, exit_deferred, with_core_commands, CoreCommand,
    CoreCommandBuffer,
};

// Checkpoint validation lives beside the checkpoint it reads.
impl CoreCommandBuffer {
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
                        None => panic!(
                            "deferred scope entered without write access rolled back a reserved clone root"
                        ),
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
        // rollback then finds nothing left to release.
        for command in self.scope.take_pending() {
            if let CoreCommand::CloneRecursiveInto { root, .. } = command {
                self.world.release_reserved_entity(root);
            }
        }
    }
}

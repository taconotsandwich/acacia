use acacia_core::engine::EntityBits;
use std::num::NonZeroU32;

use acacia_core::Entity;

use crate::engine::{NativeTaskBindings, NativeTaskRuntime, TaskWorld};
use crate::{BehaviorGraph, BehaviorVm, ExitCause, TaskExit, VmError, VmYield};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct BehaviorOwner {
    pub entity: Entity,
    pub script_type_id: u64,
    pub attachment_identity: u64,
}

impl BehaviorOwner {
    pub const fn new(entity: Entity, script_type_id: u64, attachment_identity: u64) -> Self {
        Self {
            entity,
            script_type_id,
            attachment_identity,
        }
    }

    /// A stable offset that spreads owners over `tick_interval` steps. Instances of one prefab
    /// often have evenly spaced entity indices, so the identity is mixed before it is reduced.
    pub fn tick_phase(&self, tick_interval: u32) -> u32 {
        let mut mixed = u64::from(self.entity.index()) ^ self.script_type_id;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^= mixed >> 31;
        (mixed % u64::from(tick_interval.max(1))) as u32
    }
}

/// One brain on an entity: its owner, its VM, and the native tasks the VM's
/// graph binds. Native tasks run only through [`drive`](Self::drive); a host
/// that steps the VM through [`vm_mut`](Self::vm_mut) alone answers every
/// leaf itself.
#[derive(Debug)]
pub struct BehaviorInstance {
    owner: BehaviorOwner,
    vm: BehaviorVm,
    tasks: NativeTaskRuntime,
}

impl BehaviorInstance {
    pub fn new(owner: BehaviorOwner, vm: BehaviorVm) -> Self {
        let tasks = NativeTaskRuntime::new(&vm);
        Self { owner, vm, tasks }
    }

    /// The instance with `tasks` bound to its graph's native leaves.
    pub fn with_tasks(mut self, tasks: NativeTaskBindings) -> Self {
        self.tasks.bind(tasks);
        self
    }

    pub fn owner(&self) -> BehaviorOwner {
        self.owner
    }

    pub fn vm(&self) -> &BehaviorVm {
        &self.vm
    }

    pub fn vm_mut(&mut self) -> &mut BehaviorVm {
        &mut self.vm
    }

    /// Answers the native leaves of the operation `first` began, and of each
    /// yield after them, and returns the first yield the host answers: a
    /// leaf it binds, an event, or completion. A native task's exit and
    /// feedback run here before they reach the host.
    pub fn drive(&mut self, world: &TaskWorld<'_>, first: Result<VmYield, VmError>) -> Result<VmYield, VmError> {
        self.tasks.drive(&mut self.vm, self.owner.entity, world, first)
    }

    /// Begins replacing the graph, whose native leaves `tasks` binds once
    /// the VM runs it.
    pub fn begin_swap(
        &mut self,
        graph: BehaviorGraph,
        preserve_state: bool,
        tasks: NativeTaskBindings,
    ) -> Result<VmYield, VmError> {
        let first = self.vm.begin_swap(graph, preserve_state)?;
        self.tasks.stage(tasks);
        Ok(first)
    }

    /// Ends every native task still running, latest first. A host calls it
    /// when it removes a brain whose VM will report no more exits.
    pub fn end_tasks(&mut self, world: &TaskWorld<'_>, cause: ExitCause) {
        self.tasks.end(self.owner.entity, world, cause);
    }

    /// Ends the execution for an owner that is gone, as
    /// [`BehaviorVm::release_owner`] does, and its native tasks with it.
    /// Returns every task exit the VM reported.
    pub(crate) fn release(&mut self, world: &TaskWorld<'_>) -> Vec<TaskExit> {
        let exits = self.vm.release_owner();
        self.tasks.release(self.owner.entity, world, &exits);
        exits
    }

    /// Binds the task target identifier `target` to `entity`, for the
    /// native tasks configured to act on it.
    pub fn bind_target(&mut self, target: NonZeroU32, entity: Entity) {
        self.tasks.bind_target(target, entity);
    }

    /// Unbinds the task target identifier `target`.
    pub fn unbind_target(&mut self, target: NonZeroU32) {
        self.tasks.unbind_target(target);
    }
}

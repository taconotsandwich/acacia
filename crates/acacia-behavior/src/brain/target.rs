//! The entities a brain's engine tasks act on.

use std::num::NonZeroU32;

use acacia_core::Entity;

use super::AgentBrain;
use super::error::AgentBrainError;
use super::leaves::LeafProvider;

/// The entity an engine task acts on, as a task node's `Target` field holds
/// it. The default is the entity that owns the behavior graph; any other
/// value is a name that [`AgentBrain::bind_target`] gives an entity.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct TaskTarget(u32);

impl TaskTarget {
    /// The target `value` stands for.
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// The number that stands for the target.
    pub const fn value(self) -> u32 {
        self.0
    }

    fn bindable(self) -> Result<NonZeroU32, AgentBrainError> {
        NonZeroU32::new(self.0).ok_or(AgentBrainError::InvalidTarget)
    }
}

impl<L: LeafProvider> AgentBrain<L> {
    /// Binds `target` to `entity`, for the engine tasks whose `Target` field
    /// names it. Binding it again replaces the entity. The binding survives
    /// restarts and graph replacement, and can be made before the brain has
    /// a graph; a clone starts without it.
    ///
    /// A task reads its target when it starts. One whose target is unbound,
    /// or names an entity that is gone, fails and logs why. The default
    /// target always means the behavior's owner, so binding it is refused.
    pub fn bind_target(&mut self, target: TaskTarget, entity: Entity) -> Result<(), AgentBrainError> {
        let target = target.bindable()?;
        if let Some(runner) = &self.runner {
            runner.execution.bind_target(target, Some(entity));
        }
        self.targets.insert(target, entity);
        Ok(())
    }

    /// Forgets the entity `target` names. A target that is not bound stays
    /// unbound, and the default is refused as in
    /// [`bind_target`](Self::bind_target).
    pub fn unbind_target(&mut self, target: TaskTarget) -> Result<(), AgentBrainError> {
        let target = target.bindable()?;
        if let Some(runner) = &self.runner {
            runner.execution.bind_target(target, None);
        }
        self.targets.remove(&target);
        Ok(())
    }
}

//! The leaves a brain answers a graph with: its conditions, tasks and actions
//! by name, and the typed task types its graphs can place.

use std::fmt;

use acacia_script_host::ctx::ScriptCtx;

use super::AgentBrain;
use super::task::BehaviorTaskRegistry;
use crate::typed_task::BehaviorTaskTypeError;
use crate::{LayerStatus, LeafKind};

/// The state a brain's leaves work on, and the leaves themselves.
///
/// A brain binds its leaves once per graph it adopts, so `bind_leaves` names
/// the same leaves every time. Each leaf is a function of the brain, whose
/// state derefs to `Self`, and of the owner's script context.
pub trait LeafProvider: Sized + Send + Sync + 'static {
    /// Bind every condition, task and action this brain answers.
    fn bind_leaves(table: &mut LeafTable<Self>);

    /// Register the typed task types this brain's graphs can place. None by default.
    fn register_task_types(_registry: &mut BehaviorTaskRegistry) -> Result<(), BehaviorTaskTypeError> {
        Ok(())
    }
}

pub(super) type Condition<L> = fn(&mut AgentBrain<L>, &mut ScriptCtx<'_>) -> bool;
pub(super) type Task<L> = fn(&mut AgentBrain<L>, &mut ScriptCtx<'_>) -> LayerStatus;
pub(super) type Action<L> = fn(&mut AgentBrain<L>, &mut ScriptCtx<'_>);

pub(super) enum Leaf<L> {
    Condition(Condition<L>),
    Task(Task<L>),
    Action(Action<L>),
}

impl<L> Clone for Leaf<L> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<L> Copy for Leaf<L> {}

impl<L> Leaf<L> {
    fn kind(self) -> LeafKind {
        match self {
            Self::Condition(_) => LeafKind::Condition,
            Self::Task(_) => LeafKind::Task,
            Self::Action(_) => LeafKind::Action,
        }
    }
}

/// The named leaves a brain binds. A name is bound once per kind; a second
/// binding of one name and kind fails the graph that brain adopts.
pub struct LeafTable<L> {
    leaves: Vec<(String, Leaf<L>)>,
    duplicate: Option<String>,
}

impl<L> LeafTable<L> {
    pub(super) fn new() -> Self {
        Self {
            leaves: Vec::new(),
            duplicate: None,
        }
    }

    /// Bind the condition `name`.
    pub fn condition(&mut self, name: &str, leaf: fn(&mut AgentBrain<L>, &mut ScriptCtx<'_>) -> bool) {
        self.bind(name, Leaf::Condition(leaf));
    }

    /// Bind the task `name`; it reports [`LayerStatus::Running`] to keep running.
    pub fn task(&mut self, name: &str, leaf: fn(&mut AgentBrain<L>, &mut ScriptCtx<'_>) -> LayerStatus) {
        self.bind(name, Leaf::Task(leaf));
    }

    /// Bind the action `name`.
    pub fn action(&mut self, name: &str, leaf: fn(&mut AgentBrain<L>, &mut ScriptCtx<'_>)) {
        self.bind(name, Leaf::Action(leaf));
    }

    /// Whether a leaf of any kind is bound under `name`.
    pub fn contains(&self, name: &str) -> bool {
        self.leaves.iter().any(|(bound, _)| bound == name)
    }

    /// Whether a leaf of `kind` is bound under `name`.
    pub fn contains_kind(&self, name: &str, kind: LeafKind) -> bool {
        self.get(name, kind).is_some()
    }

    pub(super) fn get(&self, name: &str, kind: LeafKind) -> Option<Leaf<L>> {
        self.leaves
            .iter()
            .find_map(|(bound, leaf)| (bound == name && leaf.kind() == kind).then_some(*leaf))
    }

    /// The first name bound twice with one kind.
    pub(super) fn duplicate(&self) -> Option<&str> {
        self.duplicate.as_deref()
    }

    fn bind(&mut self, name: &str, leaf: Leaf<L>) {
        if self.contains_kind(name, leaf.kind()) {
            self.duplicate.get_or_insert_with(|| name.to_string());
            return;
        }
        self.leaves.push((name.to_string(), leaf));
    }
}

impl<L> fmt::Debug for LeafTable<L> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_list()
            .entries(self.leaves.iter().map(|(name, leaf)| (name, leaf.kind())))
            .finish()
    }
}

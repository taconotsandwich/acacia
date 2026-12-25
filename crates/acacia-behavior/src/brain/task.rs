//! Typed tasks: reusable leaves registered by identifier, one new instance per
//! activation.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use acacia_core::Entity;
use acacia_script_host::ctx::ScriptCtx;

use super::events::FeedbackKind;
use crate::blackboard::Blackboard;
use crate::engine::NATIVE_TASK_PREFIX;
use crate::typed_task::{
    AssetTypeLookup, BehaviorBindingProblem, BehaviorTaskConfigReader, BehaviorTaskField, BehaviorTaskTypeError,
    TaskConfig, check_config, check_declaration,
};
use crate::{ExecutionId, ExitCause, LayerStatus};

/// A reusable leaf any graph can place as a typed task node. Each activation
/// gets a new instance from the factory its type registered, so instance
/// fields are per-activation state: a re-entered node starts clean.
pub trait BehaviorTask: Send + Sync + 'static {
    /// Runs once when the activation starts, before its first [`tick`](Self::tick).
    fn enter(&mut self, _context: &mut BehaviorTaskContext<'_, '_>) {}

    /// Runs on each evaluation that reaches the node while the activation
    /// lives. Any status other than [`LayerStatus::Running`] ends it.
    fn tick(&mut self, context: &mut BehaviorTaskContext<'_, '_>) -> LayerStatus;

    /// Runs exactly once when the activation ends, however it ends.
    fn exit(&mut self, _context: &mut BehaviorTaskContext<'_, '_>, _cause: ExitCause) {}

    /// Receives an outcome posted for this activation, at the start of the
    /// evaluation that delivers it.
    fn feedback(&mut self, _context: &mut BehaviorTaskContext<'_, '_>, _kind: FeedbackKind, _value: u64) {}
}

/// What a typed task sees while one of its hooks runs: the owner's script
/// context, which it derefs to, and the activation it runs for.
pub struct BehaviorTaskContext<'a, 'w> {
    cx: &'a mut ScriptCtx<'w>,
    execution: ExecutionId,
    delta_time: f32,
    blackboard: &'a mut Blackboard,
}

impl<'a, 'w> BehaviorTaskContext<'a, 'w> {
    pub(super) fn new(
        cx: &'a mut ScriptCtx<'w>,
        execution: ExecutionId,
        delta_time: f32,
        blackboard: &'a mut Blackboard,
    ) -> Self {
        Self {
            cx,
            execution,
            delta_time,
            blackboard,
        }
    }

    /// The node that owns the brain.
    pub fn owner(&self) -> Entity {
        self.cx.entity()
    }

    /// This activation. Feedback posted for it reaches this activation only.
    pub fn execution(&self) -> ExecutionId {
        self.execution
    }

    /// The time the evaluation covers, including steps a lower tick rate
    /// skipped; zero in [`BehaviorTask::exit`] and [`BehaviorTask::feedback`].
    pub fn delta_time(&self) -> f32 {
        self.delta_time
    }

    /// The owner's blackboard, which outlives any one activation.
    pub fn blackboard(&self) -> &Blackboard {
        self.blackboard
    }

    /// The owner's blackboard, to write.
    pub fn blackboard_mut(&mut self) -> &mut Blackboard {
        self.blackboard
    }
}

impl<'w> Deref for BehaviorTaskContext<'_, 'w> {
    type Target = ScriptCtx<'w>;

    fn deref(&self) -> &ScriptCtx<'w> {
        self.cx
    }
}

impl<'w> DerefMut for BehaviorTaskContext<'_, 'w> {
    fn deref_mut(&mut self) -> &mut ScriptCtx<'w> {
        self.cx
    }
}

/// Makes one task instance per activation of a bound node.
pub(super) type TaskFactory = Arc<dyn Fn() -> Box<dyn BehaviorTask> + Send + Sync>;

/// Decodes a validated configuration once, at bind, into the node's factory.
type Bind = Arc<dyn Fn(&BehaviorTaskConfigReader<'_>) -> TaskFactory + Send + Sync>;

/// A task type a graph's typed task nodes can name: its identifier, the
/// configuration fields it declares, and how it makes one task per activation.
#[derive(Clone)]
pub struct BehaviorTaskType {
    id: String,
    fields: Vec<BehaviorTaskField>,
    bind: Bind,
}

impl BehaviorTaskType {
    /// Declares a task type without configuration. Identifiers under
    /// `acacia.` are reserved for the engine's own tasks.
    pub fn of<T: BehaviorTask>(id: &str, create: fn() -> T) -> Result<Self, BehaviorTaskTypeError> {
        Self::declare(
            id,
            &[],
            Arc::new(move |_: &BehaviorTaskConfigReader<'_>| {
                Arc::new(move || Box::new(create()) as Box<dyn BehaviorTask>) as TaskFactory
            }),
        )
    }

    /// Declares a task type with typed configuration. At bind, `decode` reads
    /// a node's validated configuration once; each activation then gets a new
    /// task from `create`.
    pub fn of_configured<T, C>(
        id: &str,
        fields: &[BehaviorTaskField],
        decode: fn(&BehaviorTaskConfigReader<'_>) -> C,
        create: fn(&C) -> T,
    ) -> Result<Self, BehaviorTaskTypeError>
    where
        T: BehaviorTask,
        C: Send + Sync + 'static,
    {
        Self::declare(
            id,
            fields,
            Arc::new(move |reader: &BehaviorTaskConfigReader<'_>| {
                // Decoded once per bind: every activation of the node shares the value.
                let config = decode(reader);
                Arc::new(move || Box::new(create(&config)) as Box<dyn BehaviorTask>) as TaskFactory
            }),
        )
    }

    fn declare(id: &str, fields: &[BehaviorTaskField], bind: Bind) -> Result<Self, BehaviorTaskTypeError> {
        if id.starts_with(NATIVE_TASK_PREFIX) {
            return Err(BehaviorTaskTypeError::ReservedId(id.to_string()));
        }
        check_declaration(id, fields)?;
        Ok(Self {
            id: id.to_string(),
            fields: fields.to_vec(),
            bind,
        })
    }

    /// Validates a node's configuration, and only then decodes it. `None`
    /// when it adds problems.
    pub(super) fn bind(
        &self,
        config: &TaskConfig,
        asset_type: AssetTypeLookup<'_>,
        problems: &mut Vec<BehaviorBindingProblem>,
    ) -> Option<TaskFactory> {
        check_config(&self.id, &self.fields, config, asset_type, problems)
            .then(|| (self.bind)(&BehaviorTaskConfigReader::new(config, &self.fields)))
    }
}

impl fmt::Debug for BehaviorTaskType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("BehaviorTaskType")
            .field("id", &self.id)
            .field("fields", &self.fields)
            .finish_non_exhaustive()
    }
}

/// The task types a brain's graphs can place, by the identifier a typed task
/// node names.
#[derive(Clone, Debug, Default)]
pub struct BehaviorTaskRegistry {
    types: BTreeMap<String, BehaviorTaskType>,
}

impl BehaviorTaskRegistry {
    /// Registers a declared task type.
    pub fn register(&mut self, task_type: BehaviorTaskType) -> Result<(), BehaviorTaskTypeError> {
        if self.types.contains_key(&task_type.id) {
            return Err(BehaviorTaskTypeError::DuplicateTaskType(task_type.id));
        }
        self.types.insert(task_type.id.clone(), task_type);
        Ok(())
    }

    pub(super) fn get(&self, id: &str) -> Option<&BehaviorTaskType> {
        self.types.get(id)
    }
}

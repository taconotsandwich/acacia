//! Typed tasks: reusable leaves registered by identifier, one new instance per
//! activation.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use acacia_core::Entity;
use acacia_script_host::ctx::ScriptCtx;

use super::blackboard::Blackboard;
use super::config::{BehaviorTaskConfigReader, BehaviorTaskField, TaskConfig};
use super::error::{BehaviorBindingProblem, BehaviorBindingProblemKind, BehaviorTaskTypeError};
use super::events::FeedbackKind;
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
    /// Declares a task type without configuration.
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
        if !is_valid_id(id) {
            return Err(BehaviorTaskTypeError::InvalidId(id.to_string()));
        }
        for (index, field) in fields.iter().enumerate() {
            if fields[..index].iter().any(|other| other.name() == field.name()) {
                return Err(BehaviorTaskTypeError::DuplicateField {
                    task: id.to_string(),
                    field: field.name().to_string(),
                });
            }
        }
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
        cx: &ScriptCtx<'_>,
        problems: &mut Vec<BehaviorBindingProblem>,
    ) -> Option<TaskFactory> {
        let before = problems.len();
        for name in config.names() {
            if !self.fields.iter().any(|field| field.name() == name) {
                let message = format!("Task type '{}' has no field '{name}'.", self.id);
                problems.push(BehaviorBindingProblem::new(
                    BehaviorBindingProblemKind::UnknownField,
                    &self.id,
                    Some(name),
                    message,
                ));
            }
        }
        for field in &self.fields {
            field.validate(&self.id, config, cx, problems);
        }
        (problems.len() == before).then(|| (self.bind)(&BehaviorTaskConfigReader::new(config, &self.fields)))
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

/// The identifier rule the managed task registry applies: ASCII letters,
/// digits, `_`, `.` and `-`, not starting with `.` or `-`.
fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with(['.', '-'])
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
}

/// The live task instances of one execution, keyed by activation. The VM never
/// reuses an id, so an id not seen before is a new activation.
#[derive(Default)]
pub(super) struct TaskActivations {
    active: Vec<(ExecutionId, Box<dyn BehaviorTask>)>,
}

impl TaskActivations {
    /// Ticks the activation, creating and entering it first when it is new.
    pub(super) fn tick(&mut self, factory: &TaskFactory, context: &mut BehaviorTaskContext<'_, '_>) -> LayerStatus {
        let index = match self.index_of(context.execution) {
            Some(index) => index,
            None => {
                // Live before `enter` runs, so an `enter` that panics is still followed by its exit.
                self.active.push((context.execution, factory()));
                let index = self.active.len() - 1;
                self.active[index].1.enter(context);
                index
            }
        };
        self.active[index].1.tick(context)
    }

    pub(super) fn exit(&mut self, context: &mut BehaviorTaskContext<'_, '_>, cause: ExitCause) {
        if let Some(index) = self.index_of(context.execution) {
            let (_, mut task) = self.active.remove(index);
            task.exit(context, cause);
        }
    }

    pub(super) fn feedback(&mut self, context: &mut BehaviorTaskContext<'_, '_>, kind: FeedbackKind, value: u64) {
        if let Some(index) = self.index_of(context.execution) {
            self.active[index].1.feedback(context, kind, value);
        }
    }

    /// Takes the latest live activation, to end what no exit from the VM will report.
    pub(super) fn pop(&mut self) -> Option<(ExecutionId, Box<dyn BehaviorTask>)> {
        self.active.pop()
    }

    fn index_of(&self, execution: ExecutionId) -> Option<usize> {
        self.active.iter().position(|(id, _)| *id == execution)
    }
}

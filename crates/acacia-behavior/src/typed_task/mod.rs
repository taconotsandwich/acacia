//! What a typed task node binds and runs through, whichever host answers it:
//! the configuration the graph carries, the fields a task type declares, the
//! identifier rule, the problems binding reports, and the live activations of
//! a host's tasks. The Rust script `AgentBrain` and the engine's native task
//! host share them, so both read a node by the same rules.

mod config;

pub(crate) use config::TaskConfig;
pub use config::{BehaviorTaskConfigReader, BehaviorTaskField};

use acacia_core::AssetId;

use crate::ExecutionId;

/// The catalog type name of an asset, as the binding host finds it, or why it
/// cannot find one.
pub(crate) type AssetTypeLookup<'a> = &'a dyn Fn(AssetId) -> Result<String, String>;

/// Why one leaf of a graph cannot bind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BehaviorBindingProblemKind {
    /// A condition, task or action the graph names is not bound by the brain.
    #[cfg(feature = "native-scripts")]
    MissingLeaf,
    /// A typed task node names a task type the host did not register.
    MissingTaskType,
    /// A required configuration field has no value.
    MissingRequiredValue,
    /// A configuration value does not have the field's kind, or names no member of its choice.
    IncompatibleValue,
    /// A configuration value names a field the task type does not declare.
    UnknownField,
    /// A configuration value references an asset that does not resolve to the field's type.
    UnresolvedAsset,
    /// An engine task writes a component the brain's script does not declare.
    #[cfg(feature = "native-scripts")]
    UndeclaredWrite,
}

/// One reason a graph cannot bind, reported before the graph runs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BehaviorBindingProblem {
    pub(crate) kind: BehaviorBindingProblemKind,
    /// The leaf the graph requires.
    pub(crate) leaf: String,
    /// The configuration field at fault, or `None` for the leaf itself.
    pub(crate) field: Option<String>,
    pub(crate) message: String,
}

impl BehaviorBindingProblem {
    pub(crate) fn new(kind: BehaviorBindingProblemKind, leaf: &str, field: Option<&str>, message: String) -> Self {
        Self {
            kind,
            leaf: leaf.to_string(),
            field: field.map(str::to_string),
            message,
        }
    }
}

/// Why a task type cannot be declared or registered.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum BehaviorTaskTypeError {
    #[error("'{0}' is not a valid task type identifier")]
    InvalidId(String),
    #[error("task type identifier '{0}' starts with 'acacia.', which is reserved for the engine's own tasks")]
    ReservedId(String),
    #[error("task type '{task}' declares field '{field}' twice")]
    DuplicateField { task: String, field: String },
    #[error("task type '{0}' is already registered")]
    DuplicateTaskType(String),
}

/// Refuses a declaration whose identifier breaks the identifier rule or
/// whose fields repeat a name.
pub(crate) fn check_declaration(id: &str, fields: &[BehaviorTaskField]) -> Result<(), BehaviorTaskTypeError> {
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
    Ok(())
}

/// Adds every problem a node of task type `id` has with its configuration:
/// a value for a field the type does not declare, and every declared field
/// the value refuses. Whether it added none.
pub(crate) fn check_config(
    id: &str,
    fields: &[BehaviorTaskField],
    config: &TaskConfig,
    asset_type: AssetTypeLookup<'_>,
    problems: &mut Vec<BehaviorBindingProblem>,
) -> bool {
    let before = problems.len();
    for name in config.names() {
        if !fields.iter().any(|field| field.name() == name) {
            let message = format!("Task type '{id}' has no field '{name}'.");
            problems.push(BehaviorBindingProblem::new(
                BehaviorBindingProblemKind::UnknownField,
                id,
                Some(name),
                message,
            ));
        }
    }
    for field in fields {
        field.validate(id, config, asset_type, problems);
    }
    problems.len() == before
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
pub(crate) struct TaskActivations<T: ?Sized> {
    active: Vec<(ExecutionId, Box<T>)>,
}

impl<T: ?Sized> Default for TaskActivations<T> {
    fn default() -> Self {
        Self { active: Vec::new() }
    }
}

impl<T: ?Sized> TaskActivations<T> {
    /// The activation `execution` names, made by `create` when it is new,
    /// and whether it is new. A new one is live before its host enters it,
    /// so an `enter` that panics is still followed by its exit.
    pub(crate) fn activate(&mut self, execution: ExecutionId, create: impl FnOnce() -> Box<T>) -> (&mut T, bool) {
        match self.index_of(execution) {
            Some(index) => (&mut *self.active[index].1, false),
            None => {
                self.active.push((execution, create()));
                let index = self.active.len() - 1;
                (&mut *self.active[index].1, true)
            }
        }
    }

    pub(crate) fn get_mut(&mut self, execution: ExecutionId) -> Option<&mut T> {
        let index = self.index_of(execution)?;
        Some(&mut *self.active[index].1)
    }

    /// Takes the activation out, so its host can end it.
    pub(crate) fn remove(&mut self, execution: ExecutionId) -> Option<Box<T>> {
        let index = self.index_of(execution)?;
        Some(self.active.remove(index).1)
    }

    /// Takes the latest live activation, to end what no exit from the VM will report.
    pub(crate) fn pop(&mut self) -> Option<(ExecutionId, Box<T>)> {
        self.active.pop()
    }

    pub(crate) fn executions(&self) -> impl Iterator<Item = ExecutionId> + '_ {
        self.active.iter().map(|(execution, _)| *execution)
    }

    fn index_of(&self, execution: ExecutionId) -> Option<usize> {
        self.active.iter().position(|(id, _)| *id == execution)
    }
}

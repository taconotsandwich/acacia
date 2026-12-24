//! Native tasks: typed tasks the engine implements in Rust, which the behavior
//! runtime answers itself instead of yielding them to a script host.

use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroU32;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::Component;

use super::{NATIVE_TASK_PREFIX, TaskWorld};
#[cfg(feature = "graph-authoring")]
use crate::authoring::{BehaviorTaskChoices, BehaviorTaskClaim};
use crate::blackboard::Blackboard;
use crate::typed_task::{
    AssetTypeLookup, BehaviorBindingProblem, BehaviorTaskConfigReader, BehaviorTaskField, BehaviorTaskTypeError,
    TaskConfig, check_config, check_declaration,
};
use crate::{BehaviorOutcome, ExecutionId, ExitCause, LayerStatus};

/// A typed task the engine implements. Each activation gets a new instance
/// from its type's factory, so instance fields are per-activation state, as
/// for a script `BehaviorTask`.
pub trait NativeTask: Send + Sync + 'static {
    /// Runs once when the activation starts, before its first [`tick`](Self::tick).
    fn enter(&mut self, _context: &mut NativeTaskContext<'_, '_>) {}

    /// Runs on each evaluation that reaches the node while the activation
    /// lives. Any status other than [`LayerStatus::Running`] ends it.
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus;

    /// Runs exactly once when the activation ends, however it ends.
    fn exit(&mut self, _context: &mut NativeTaskContext<'_, '_>, _cause: ExitCause) {}

    /// Receives an outcome posted for this activation, at the start of the
    /// evaluation that delivers it.
    fn feedback(&mut self, _context: &mut NativeTaskContext<'_, '_>, _outcome: BehaviorOutcome) {}
}

/// What a native task sees while one of its hooks runs: the brain's owner,
/// the activation, the world, and the state the brain's native tasks share.
pub struct NativeTaskContext<'a, 'w> {
    world: &'a TaskWorld<'w>,
    owner: Entity,
    execution: ExecutionId,
    delta_time: f32,
    state: &'a mut Blackboard,
    targets: &'a BTreeMap<NonZeroU32, Entity>,
}

impl<'a, 'w> NativeTaskContext<'a, 'w> {
    pub(crate) fn new(
        world: &'a TaskWorld<'w>,
        owner: Entity,
        execution: ExecutionId,
        delta_time: f32,
        state: &'a mut Blackboard,
        targets: &'a BTreeMap<NonZeroU32, Entity>,
    ) -> Self {
        Self {
            world,
            owner,
            execution,
            delta_time,
            state,
            targets,
        }
    }

    /// The entity whose brain runs the task.
    pub fn owner(&self) -> Entity {
        self.owner
    }

    /// This activation. Feedback posted for it reaches this activation only.
    pub fn execution(&self) -> ExecutionId {
        self.execution
    }

    /// The time the evaluation covers; zero in [`NativeTask::exit`] and
    /// [`NativeTask::feedback`].
    pub fn delta_time(&self) -> f32 {
        self.delta_time
    }

    /// The world the brain's host lets its tasks read and write.
    pub fn world(&self) -> &'a TaskWorld<'w> {
        self.world
    }

    /// The working memory the brain's native tasks share, which outlives any
    /// one activation.
    pub fn state(&self) -> &Blackboard {
        self.state
    }

    /// The shared working memory, to write.
    pub fn state_mut(&mut self) -> &mut Blackboard {
        self.state
    }

    /// The entity a task target identifier names: the owner for zero,
    /// otherwise what the brain's host bound it to, if anything.
    pub fn target(&self, target: u32) -> Option<Entity> {
        match NonZeroU32::new(target) {
            None => Some(self.owner),
            Some(target) => self.targets.get(&target).copied(),
        }
    }
}

/// Makes one task instance per activation of a bound node.
pub(crate) type NativeTaskFactory = Arc<dyn Fn() -> Box<dyn NativeTask> + Send + Sync>;

/// Decodes a validated configuration once, at bind, into the node's factory.
type Bind = Arc<dyn Fn(&BehaviorTaskConfigReader<'_>) -> NativeTaskFactory + Send + Sync>;

/// A native task type: its identifier under `acacia.`, the configuration
/// fields it declares, how it makes one task per activation, and the
/// components its tasks write.
#[derive(Clone)]
pub struct NativeTaskType {
    id: String,
    fields: Vec<BehaviorTaskField>,
    bind: Bind,
    writes: Vec<&'static str>,
    #[cfg(feature = "graph-authoring")]
    listing: NativeTaskListing,
}

impl NativeTaskType {
    /// Declares a task type without configuration.
    pub fn of<T: NativeTask>(id: &str, create: fn() -> T) -> Result<Self, BehaviorTaskTypeError> {
        Self::declare(
            id,
            &[],
            Arc::new(move |_: &BehaviorTaskConfigReader<'_>| {
                Arc::new(move || Box::new(create()) as Box<dyn NativeTask>) as NativeTaskFactory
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
        T: NativeTask,
        C: Send + Sync + 'static,
    {
        Self::declare(
            id,
            fields,
            Arc::new(move |reader: &BehaviorTaskConfigReader<'_>| {
                let config = decode(reader);
                Arc::new(move || Box::new(create(&config)) as Box<dyn NativeTask>) as NativeTaskFactory
            }),
        )
    }

    fn declare(id: &str, fields: &[BehaviorTaskField], bind: Bind) -> Result<Self, BehaviorTaskTypeError> {
        if !id.starts_with(NATIVE_TASK_PREFIX) {
            return Err(BehaviorTaskTypeError::InvalidId(id.to_string()));
        }
        check_declaration(id, fields)?;
        Ok(Self {
            id: id.to_string(),
            fields: fields.to_vec(),
            bind,
            writes: Vec::new(),
            #[cfg(feature = "graph-authoring")]
            listing: NativeTaskListing::default(),
        })
    }

    /// Declares that the type's tasks write `T`, so a host that declares
    /// its world access can declare that write for them.
    pub fn with_write<T: Component>(mut self) -> Self {
        if !self.writes.contains(&T::name()) {
            self.writes.push(T::name());
        }
        self
    }

    /// The identifier typed task nodes name the type by.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The components the type's tasks write, by component name.
    pub fn writes(&self) -> &[&'static str] {
        &self.writes
    }

    /// Validates a node's configuration, and only then decodes it. `None`
    /// when it adds problems.
    pub(crate) fn bind(
        &self,
        config: &TaskConfig,
        asset_type: AssetTypeLookup<'_>,
        problems: &mut Vec<BehaviorBindingProblem>,
    ) -> Option<NativeTaskFactory> {
        check_config(&self.id, &self.fields, config, asset_type, problems)
            .then(|| (self.bind)(&BehaviorTaskConfigReader::new(config, &self.fields)))
    }
}

/// What the editor's task catalog shows of a native task type beyond its
/// fields: the palette name, category and tooltip, and for each field the
/// enum type its choice keys use, where its choices come from and what it
/// claims.
#[cfg(feature = "graph-authoring")]
#[derive(Clone, Debug, Default)]
pub(crate) struct NativeTaskListing {
    pub(crate) name: Option<String>,
    pub(crate) category: Option<String>,
    pub(crate) tooltip: Option<String>,
    pub(crate) fields: BTreeMap<String, NativeFieldListing>,
}

/// What the editor's task catalog shows of one field of a native task type.
#[cfg(feature = "graph-authoring")]
#[derive(Clone, Debug, Default)]
pub(crate) struct NativeFieldListing {
    pub(crate) enum_type: Option<String>,
    pub(crate) choices: Option<BehaviorTaskChoices>,
    pub(crate) claim: Option<BehaviorTaskClaim>,
}

#[cfg(feature = "graph-authoring")]
impl NativeTaskType {
    /// The name the editor's palette shows the type by; its id without one.
    pub fn with_name(mut self, name: &str) -> Self {
        self.listing.name = Some(name.to_string());
        self
    }

    /// The palette category the editor files the type under.
    pub fn with_category(mut self, category: &str) -> Self {
        self.listing.category = Some(category.to_string());
        self
    }

    /// The help the editor shows for the type.
    pub fn with_tooltip(mut self, tooltip: &str) -> Self {
        self.listing.tooltip = Some(tooltip.to_string());
        self
    }

    /// The enum type choice field `field` keys its members by in documents,
    /// as `acacia.behavior.task_enum.<enum_type>.<Member>`.
    pub fn with_enum_type(mut self, field: &str, enum_type: &str) -> Self {
        self.field_listing(field).enum_type = Some(enum_type.to_string());
        self
    }

    /// Where the editor reads the values it offers for `field` from.
    pub fn with_choices(mut self, field: &str, choices: BehaviorTaskChoices) -> Self {
        self.field_listing(field).choices = Some(choices);
        self
    }

    /// What `field`'s value claims while a task of the type runs.
    pub fn with_claim(mut self, field: &str, claim: BehaviorTaskClaim) -> Self {
        self.field_listing(field).claim = Some(claim);
        self
    }

    pub(crate) fn fields(&self) -> &[BehaviorTaskField] {
        &self.fields
    }

    pub(crate) fn listing(&self) -> &NativeTaskListing {
        &self.listing
    }

    fn field_listing(&mut self, field: &str) -> &mut NativeFieldListing {
        self.listing.fields.entry(field.to_string()).or_default()
    }
}

impl fmt::Debug for NativeTaskType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NativeTaskType")
            .field("id", &self.id)
            .field("fields", &self.fields)
            .field("writes", &self.writes)
            .finish_non_exhaustive()
    }
}

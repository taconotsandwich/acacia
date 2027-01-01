//! The pose parameter tasks: set a bool, int, float or vector parameter on
//! an `Animator3D`, for good or while the task runs, and fire a trigger.

use acacia_core::engine::ToScript;
use std::sync::Arc;

use acacia_animation_core::{AnimationParameterKind, AnimationParameterName};
use acacia_animation3d::Animator3D;
use acacia_animation3d::engine;
use acacia_behavior::engine::{BehaviorTaskConfigReader, BehaviorTaskField};
use acacia_behavior::engine::{NativeTask, NativeTaskContext, NativeTaskType};
use acacia_behavior::{ExitCause, LayerStatus};
use acacia_core::Entity;
use acacia_core::playback::PlaybackOwner;
use acacia_loader::AssetServer;
use acacia_value::Value;
use glam::Vec3;

use crate::playback::{TaskFailure, fail, issue_owner, read_animator, read_entity, target_field};
use crate::pose::{NO_ANIMATOR, graph_field};

pub(crate) const SET_BOOL: &str = "acacia.animation3d.set-bool";
pub(crate) const SET_INT: &str = "acacia.animation3d.set-int";
pub(crate) const SET_FLOAT: &str = "acacia.animation3d.set-float";
pub(crate) const SET_VECTOR3: &str = "acacia.animation3d.set-vector3";
pub(crate) const FIRE_TRIGGER: &str = "acacia.animation3d.fire-trigger";

fn kind_name(kind: AnimationParameterKind) -> &'static str {
    match kind {
        AnimationParameterKind::Float => "Float",
        AnimationParameterKind::Bool => "Bool",
        AnimationParameterKind::Int => "Int",
        AnimationParameterKind::Trigger => "Trigger",
        AnimationParameterKind::Vec3 => "Vector3",
    }
}

/// What the animator's graph says of a parameter name.
enum Lookup {
    Found(AnimationParameterKind),
    /// The graph has not arrived, so its parameters are not known.
    Pending,
    Unknown,
}

/// The animator a parameter task writes, found and checked once per
/// activation, and the owner of the override it holds, if any.
struct Prepared {
    task: &'static str,
    target: u32,
    parameter: Arc<str>,
    kind: AnimationParameterKind,
    entity: Option<Entity>,
    owner: PlaybackOwner,
}

impl Prepared {
    fn new(task: &'static str, target: u32, parameter: Arc<str>, kind: AnimationParameterKind) -> Self {
        Self {
            task,
            target,
            parameter,
            kind,
            entity: None,
            owner: PlaybackOwner::NONE,
        }
    }

    /// The animator's entity once its graph declares the parameter with
    /// the task's kind; otherwise what the tick answers.
    fn prepare(&mut self, context: &NativeTaskContext<'_, '_>) -> Result<Entity, LayerStatus> {
        if let Some(entity) = self.entity {
            return Ok(entity);
        }
        let server = context.world().resource::<AssetServer>();
        let parameter = &*self.parameter;
        let Some((entity, lookup)) =
            read_animator(context, self.task, self.target, NO_ANIMATOR, |animator: &Animator3D| {
                match acacia_animation_core::engine::parameter_layout_kind_of(
                    engine::animator_parameter_layout(animator),
                    parameter,
                ) {
                    Some(kind) => Lookup::Found(kind),
                    None if server
                        .as_deref()
                        .is_some_and(|server| engine::animator_is_graph_pending(animator, server)) =>
                    {
                        Lookup::Pending
                    }
                    None => Lookup::Unknown,
                }
            })
        else {
            return Err(LayerStatus::Failure);
        };
        match lookup {
            Lookup::Pending => Err(LayerStatus::Running),
            Lookup::Unknown => Err(fail(
                self.task,
                TaskFailure::UnknownParameter,
                &format!("The graph declares no parameter '{parameter}'."),
            )),
            Lookup::Found(kind) if kind != self.kind => Err(fail(
                self.task,
                TaskFailure::IncompatibleParameter,
                &format!(
                    "Parameter '{parameter}' is {}, not {}.",
                    kind_name(kind),
                    kind_name(self.kind)
                ),
            )),
            Lookup::Found(_) => {
                self.entity = Some(entity);
                Ok(entity)
            }
        }
    }

    /// The owner of the task's override, issued on first use.
    fn override_owner(&mut self, context: &NativeTaskContext<'_, '_>) -> PlaybackOwner {
        if self.owner == PlaybackOwner::NONE {
            self.owner = issue_owner(context.world());
        }
        self.owner
    }

    /// Ends the task's override, which hands the parameter back to what
    /// set it before or since.
    fn release(&mut self, context: &NativeTaskContext<'_, '_>) {
        let owner = std::mem::replace(&mut self.owner, PlaybackOwner::NONE);
        if let Some(entity) = self.entity
            && owner != PlaybackOwner::NONE
        {
            context
                .world()
                .write::<Animator3D>(entity, move |animator| animator.release_owner(owner));
        }
    }
}

/// A value a set task writes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum PoseValue {
    Bool(bool),
    Int(i32),
    Float(f32),
    Vector3(Vec3),
}

impl PoseValue {
    fn kind(self) -> AnimationParameterKind {
        match self {
            Self::Bool(_) => AnimationParameterKind::Bool,
            Self::Int(_) => AnimationParameterKind::Int,
            Self::Float(_) => AnimationParameterKind::Float,
            Self::Vector3(_) => AnimationParameterKind::Vec3,
        }
    }

    fn is_finite(self) -> bool {
        match self {
            Self::Bool(_) | Self::Int(_) => true,
            Self::Float(value) => value.is_finite(),
            Self::Vector3(value) => value.is_finite(),
        }
    }

    fn value(self) -> Value {
        match self {
            Self::Bool(value) => Value::Bool(value),
            Self::Int(value) => Value::Int(i64::from(value)),
            Self::Float(value) => Value::from_f32(value),
            Self::Vector3(value) => Value::Vec3(value.to_script()),
        }
    }
}

/// A checked write of a parameter's value.
enum PoseWrite {
    Bool((AnimationParameterName, bool)),
    Int((AnimationParameterName, i32)),
    Float((AnimationParameterName, f32)),
    Vector3((AnimationParameterName, Vec3)),
}

impl PoseWrite {
    fn check(animator: &Animator3D, name: &str, value: PoseValue) -> Result<Self, &'static str> {
        let name = AnimationParameterName::new(name);
        match value {
            PoseValue::Bool(value) => engine::check_set_bool(animator, name, value).map(Self::Bool),
            PoseValue::Int(value) => engine::check_set_int(animator, name, value).map(Self::Int),
            PoseValue::Float(value) => engine::check_set_float(animator, name, value).map(Self::Float),
            PoseValue::Vector3(value) => engine::check_set_vec3(animator, name, value).map(Self::Vector3),
        }
    }

    fn apply(self, animator: &mut Animator3D) {
        match self {
            Self::Bool(write) => engine::apply_set_bool(animator, write),
            Self::Int(write) => engine::apply_set_int(animator, write),
            Self::Float(write) => engine::apply_set_float(animator, write),
            Self::Vector3(write) => engine::apply_set_vec3(animator, write),
        }
    }
}

#[derive(Clone, Debug)]
struct SetConfig {
    parameter: Arc<str>,
    value: PoseValue,
    target: u32,
    while_running: bool,
}

/// Sets a parameter for good and succeeds, or overrides it for as long as
/// the task runs.
struct SetParameter {
    value: PoseValue,
    while_running: bool,
    prepared: Prepared,
    overriding: bool,
}

impl SetParameter {
    fn of(task: &'static str, config: &SetConfig) -> Self {
        Self {
            value: config.value,
            while_running: config.while_running,
            prepared: Prepared::new(task, config.target, config.parameter.clone(), config.value.kind()),
            overriding: false,
        }
    }
}

impl NativeTask for SetParameter {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        if self.overriding {
            return LayerStatus::Running;
        }
        let entity = match self.prepared.prepare(context) {
            Ok(entity) => entity,
            Err(status) => return status,
        };
        let task = self.prepared.task;
        let value = self.value;
        if !self.while_running {
            let parameter = &*self.prepared.parameter;
            let Some(checked) = read_entity(context, task, entity, NO_ANIMATOR, |animator: &Animator3D| {
                PoseWrite::check(animator, parameter, value)
            }) else {
                return LayerStatus::Failure;
            };
            return match checked {
                Ok(write) => {
                    context
                        .world()
                        .write::<Animator3D>(entity, move |animator| write.apply(animator));
                    LayerStatus::Success
                }
                Err(message) => fail(task, TaskFailure::InvalidConfiguration, message),
            };
        }
        if !value.is_finite() {
            return fail(
                task,
                TaskFailure::InvalidConfiguration,
                "An override value must be finite.",
            );
        }
        if read_entity(context, task, entity, NO_ANIMATOR, |_: &Animator3D| ()).is_none() {
            return LayerStatus::Failure;
        }
        let owner = self.prepared.override_owner(context);
        let parameter = self.prepared.parameter.clone();
        context.world().write::<Animator3D>(entity, move |animator| {
            engine::animator_set_owned_parameter(animator, owner, &parameter, value.value());
        });
        self.overriding = true;
        LayerStatus::Running
    }

    fn exit(&mut self, context: &mut NativeTaskContext<'_, '_>, _cause: ExitCause) {
        self.prepared.release(context);
    }
}

/// Fires a trigger, which the animator's next evaluation consumes.
struct FireTrigger(Prepared);

impl NativeTask for FireTrigger {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let entity = match self.0.prepare(context) {
            Ok(entity) => entity,
            Err(status) => return status,
        };
        let parameter = &*self.0.parameter;
        let Some(checked) = read_entity(context, FIRE_TRIGGER, entity, NO_ANIMATOR, |animator: &Animator3D| {
            engine::check_set_trigger(animator, AnimationParameterName::new(parameter))
        }) else {
            return LayerStatus::Failure;
        };
        match checked {
            Ok(name) => {
                context
                    .world()
                    .write::<Animator3D>(entity, move |animator| engine::apply_set_trigger(animator, name));
                LayerStatus::Success
            }
            Err(message) => fail(FIRE_TRIGGER, TaskFailure::InvalidConfiguration, message),
        }
    }
}

#[derive(Clone, Debug)]
struct TriggerConfig {
    parameter: Arc<str>,
    target: u32,
}

fn parameter(reader: &BehaviorTaskConfigReader<'_>) -> Arc<str> {
    reader.string("Parameter").unwrap_or_default().into()
}

fn set_config(reader: &BehaviorTaskConfigReader<'_>, value: PoseValue) -> SetConfig {
    SetConfig {
        parameter: parameter(reader),
        value,
        target: reader.identifier("Target"),
        while_running: reader.enum_name("Scope") == "WhileRunning",
    }
}

/// The fields of a set task, with the value fields between `Parameter`
/// and `Target`.
fn set_fields(value: &[BehaviorTaskField]) -> Vec<BehaviorTaskField> {
    let mut fields = vec![BehaviorTaskField::string("Parameter", true, None)];
    fields.extend_from_slice(value);
    fields.extend([
        target_field(),
        BehaviorTaskField::choice("Scope", false, &["Persist", "WhileRunning"], Some("Persist")),
        graph_field(),
    ]);
    fields
}

pub(crate) fn task_types() -> [NativeTaskType; 5] {
    [
        NativeTaskType::of_configured(
            SET_BOOL,
            &set_fields(&[BehaviorTaskField::bool("Value", true, false)]),
            |reader| set_config(reader, PoseValue::Bool(reader.bool("Value"))),
            |config| SetParameter::of(SET_BOOL, config),
        ),
        NativeTaskType::of_configured(
            SET_INT,
            &set_fields(&[BehaviorTaskField::int("Value", true, 0)]),
            |reader| set_config(reader, PoseValue::Int(reader.int("Value"))),
            |config| SetParameter::of(SET_INT, config),
        ),
        NativeTaskType::of_configured(
            SET_FLOAT,
            &set_fields(&[BehaviorTaskField::float("Value", true, 0.0)]),
            |reader| set_config(reader, PoseValue::Float(reader.float("Value"))),
            |config| SetParameter::of(SET_FLOAT, config),
        ),
        NativeTaskType::of_configured(
            SET_VECTOR3,
            &set_fields(&[
                BehaviorTaskField::float("X", true, 0.0),
                BehaviorTaskField::float("Y", true, 0.0),
                BehaviorTaskField::float("Z", true, 0.0),
            ]),
            |reader| {
                let value = Vec3::new(reader.float("X"), reader.float("Y"), reader.float("Z"));
                set_config(reader, PoseValue::Vector3(value))
            },
            |config| SetParameter::of(SET_VECTOR3, config),
        ),
        NativeTaskType::of_configured(
            FIRE_TRIGGER,
            &[
                BehaviorTaskField::string("Parameter", true, None),
                target_field(),
                graph_field(),
            ],
            |reader| TriggerConfig {
                parameter: parameter(reader),
                target: reader.identifier("Target"),
            },
            |config| {
                FireTrigger(Prepared::new(
                    FIRE_TRIGGER,
                    config.target,
                    config.parameter.clone(),
                    AnimationParameterKind::Trigger,
                ))
            },
        ),
    ]
    .map(|declared| {
        declared
            .expect("the parameter task types declare valid fields")
            .with_write::<Animator3D>()
    })
}

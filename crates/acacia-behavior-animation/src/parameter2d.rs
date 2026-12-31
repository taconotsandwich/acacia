//! 2D animation graph parameter tasks: set a bool, int, or float parameter on
//! an [`Animator2D`], persistently or while the task runs, and fire a trigger.

use std::sync::Arc;

use acacia_animation_core::{AnimationParameterKind, AnimationParameterName};
use acacia_animation2d::{Animator2D, engine};
use acacia_behavior::engine::{NativeTask, NativeTaskContext, NativeTaskType};
use acacia_behavior::script::{BehaviorTaskConfigReader, BehaviorTaskField};
use acacia_behavior::{ExitCause, LayerStatus};
use acacia_core::Entity;
use acacia_core::playback::{PlaybackOwner, PlaybackStop};
use acacia_loader::AssetServer;
use acacia_value::Value;

use crate::playback::{TaskFailure, fail, issue_owner, read_animator, read_entity, target_field};
use crate::skeletal2d_graph::{NO_ANIMATOR_2D, graph_2d_field};

pub(crate) const SET_BOOL_2D: &str = "acacia.animation2d.set-bool";
pub(crate) const SET_INT_2D: &str = "acacia.animation2d.set-int";
pub(crate) const SET_FLOAT_2D: &str = "acacia.animation2d.set-float";
pub(crate) const FIRE_TRIGGER_2D: &str = "acacia.animation2d.fire-trigger";

fn kind_name(kind: AnimationParameterKind) -> &'static str {
    match kind {
        AnimationParameterKind::Float => "Float",
        AnimationParameterKind::Bool => "Bool",
        AnimationParameterKind::Int => "Int",
        AnimationParameterKind::Trigger => "Trigger",
        AnimationParameterKind::Vec3 => "Vector3",
    }
}

enum Lookup2D {
    Found(AnimationParameterKind),
    Pending,
    Unknown,
}

struct Prepared2D {
    task: &'static str,
    target: u32,
    parameter: Arc<str>,
    kind: AnimationParameterKind,
    entity: Option<Entity>,
    owner: PlaybackOwner,
}

impl Prepared2D {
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

    fn prepare(&mut self, context: &NativeTaskContext<'_, '_>) -> Result<Entity, LayerStatus> {
        if let Some(entity) = self.entity {
            return Ok(entity);
        }
        let server = context.world().resource::<AssetServer>();
        let parameter = &*self.parameter;
        let Some((entity, lookup)) = read_animator(
            context,
            self.task,
            self.target,
            NO_ANIMATOR_2D,
            |animator: &Animator2D| match acacia_animation_core::engine::parameter_layout_kind_of(
                engine::animator_2d_parameter_layout(animator),
                parameter,
            ) {
                Some(kind) => Lookup2D::Found(kind),
                None if server
                    .as_deref()
                    .is_some_and(|server| engine::animator_2d_is_graph_pending(animator, server)) =>
                {
                    Lookup2D::Pending
                }
                None => Lookup2D::Unknown,
            },
        ) else {
            return Err(LayerStatus::Failure);
        };
        match lookup {
            Lookup2D::Pending => Err(LayerStatus::Running),
            Lookup2D::Unknown => Err(fail(
                self.task,
                TaskFailure::UnknownParameter,
                &format!("The 2D graph declares no parameter '{parameter}'."),
            )),
            Lookup2D::Found(kind) if kind != self.kind => Err(fail(
                self.task,
                TaskFailure::IncompatibleParameter,
                &format!(
                    "Parameter '{parameter}' is {}, not {}.",
                    kind_name(kind),
                    kind_name(self.kind)
                ),
            )),
            Lookup2D::Found(_) => {
                self.entity = Some(entity);
                Ok(entity)
            }
        }
    }

    fn override_owner(&mut self, context: &NativeTaskContext<'_, '_>) -> PlaybackOwner {
        if self.owner == PlaybackOwner::NONE {
            self.owner = issue_owner(context.world());
        }
        self.owner
    }

    fn release(&mut self, context: &NativeTaskContext<'_, '_>) {
        let owner = std::mem::replace(&mut self.owner, PlaybackOwner::NONE);
        if let Some(entity) = self.entity
            && owner != PlaybackOwner::NONE
        {
            context.world().write::<Animator2D>(entity, move |animator| {
                animator.release_owner(owner, PlaybackStop::Immediate)
            });
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ParamValue2D {
    Bool(bool),
    Int(i32),
    Float(f32),
}

impl ParamValue2D {
    fn kind(self) -> AnimationParameterKind {
        match self {
            Self::Bool(_) => AnimationParameterKind::Bool,
            Self::Int(_) => AnimationParameterKind::Int,
            Self::Float(_) => AnimationParameterKind::Float,
        }
    }

    fn is_finite(self) -> bool {
        match self {
            Self::Bool(_) | Self::Int(_) => true,
            Self::Float(v) => v.is_finite(),
        }
    }

    fn value(self) -> Value {
        match self {
            Self::Bool(v) => Value::Bool(v),
            Self::Int(v) => Value::Int(i64::from(v)),
            Self::Float(v) => Value::from_f32(v),
        }
    }
}

enum ParamWrite2D {
    Bool((AnimationParameterName, bool)),
    Int((AnimationParameterName, i32)),
    Float((AnimationParameterName, f32)),
}

impl ParamWrite2D {
    fn check(animator: &Animator2D, name: &str, value: ParamValue2D) -> Result<Self, &'static str> {
        let name = AnimationParameterName::new(name);
        match value {
            ParamValue2D::Bool(v) => engine::check_animator_2d_set_bool(animator, name, v).map(Self::Bool),
            ParamValue2D::Int(v) => engine::check_animator_2d_set_int(animator, name, v).map(Self::Int),
            ParamValue2D::Float(v) => engine::check_animator_2d_set_float(animator, name, v).map(Self::Float),
        }
    }

    fn apply(self, animator: &mut Animator2D) {
        match self {
            Self::Bool(w) => engine::apply_animator_2d_set_bool(animator, w),
            Self::Int(w) => engine::apply_animator_2d_set_int(animator, w),
            Self::Float(w) => engine::apply_animator_2d_set_float(animator, w),
        }
    }
}

#[derive(Clone, Debug)]
struct SetConfig2D {
    parameter: Arc<str>,
    value: ParamValue2D,
    target: u32,
    while_running: bool,
}

struct SetParameter2D {
    value: ParamValue2D,
    while_running: bool,
    prepared: Prepared2D,
    overriding: bool,
}

impl SetParameter2D {
    fn of(task: &'static str, config: &SetConfig2D) -> Self {
        Self {
            value: config.value,
            while_running: config.while_running,
            prepared: Prepared2D::new(task, config.target, config.parameter.clone(), config.value.kind()),
            overriding: false,
        }
    }
}

impl NativeTask for SetParameter2D {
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
            let Some(checked) = read_entity(context, task, entity, NO_ANIMATOR_2D, |animator: &Animator2D| {
                ParamWrite2D::check(animator, parameter, value)
            }) else {
                return LayerStatus::Failure;
            };
            return match checked {
                Ok(write) => {
                    context
                        .world()
                        .write::<Animator2D>(entity, move |animator| write.apply(animator));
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
        if read_entity(context, task, entity, NO_ANIMATOR_2D, |_: &Animator2D| ()).is_none() {
            return LayerStatus::Failure;
        }
        let owner = self.prepared.override_owner(context);
        let parameter = self.prepared.parameter.clone();
        context.world().write::<Animator2D>(entity, move |animator| {
            engine::animator_2d_set_owned_parameter(animator, owner, &parameter, value.value());
        });
        self.overriding = true;
        LayerStatus::Running
    }

    fn exit(&mut self, context: &mut NativeTaskContext<'_, '_>, _cause: ExitCause) {
        self.prepared.release(context);
    }
}

struct FireTrigger2D(Prepared2D);

impl NativeTask for FireTrigger2D {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let entity = match self.0.prepare(context) {
            Ok(entity) => entity,
            Err(status) => return status,
        };
        let parameter = &*self.0.parameter;
        let Some(checked) = read_entity(
            context,
            FIRE_TRIGGER_2D,
            entity,
            NO_ANIMATOR_2D,
            |animator: &Animator2D| {
                engine::check_animator_2d_set_trigger(animator, AnimationParameterName::new(parameter))
            },
        ) else {
            return LayerStatus::Failure;
        };
        match checked {
            Ok(name) => {
                context.world().write::<Animator2D>(entity, move |animator| {
                    engine::apply_animator_2d_set_trigger(animator, name)
                });
                LayerStatus::Success
            }
            Err(message) => fail(FIRE_TRIGGER_2D, TaskFailure::InvalidConfiguration, message),
        }
    }
}

#[derive(Clone, Debug)]
struct TriggerConfig2D {
    parameter: Arc<str>,
    target: u32,
}

fn parameter(reader: &BehaviorTaskConfigReader<'_>) -> Arc<str> {
    reader.string("Parameter").unwrap_or_default().into()
}

fn set_config(reader: &BehaviorTaskConfigReader<'_>, value: ParamValue2D) -> SetConfig2D {
    SetConfig2D {
        parameter: parameter(reader),
        value,
        target: reader.identifier("Target"),
        while_running: reader.enum_name("Scope") == "WhileRunning",
    }
}

fn set_fields(value: &[BehaviorTaskField]) -> Vec<BehaviorTaskField> {
    let mut fields = vec![BehaviorTaskField::string("Parameter", true, None)];
    fields.extend_from_slice(value);
    fields.extend([
        target_field(),
        BehaviorTaskField::choice("Scope", false, &["Persist", "WhileRunning"], Some("Persist")),
        graph_2d_field(),
    ]);
    fields
}

pub(crate) fn task_types() -> [NativeTaskType; 4] {
    [
        NativeTaskType::of_configured(
            SET_BOOL_2D,
            &set_fields(&[BehaviorTaskField::bool("Value", true, false)]),
            |reader| set_config(reader, ParamValue2D::Bool(reader.bool("Value"))),
            |config| SetParameter2D::of(SET_BOOL_2D, config),
        ),
        NativeTaskType::of_configured(
            SET_INT_2D,
            &set_fields(&[BehaviorTaskField::int("Value", true, 0)]),
            |reader| set_config(reader, ParamValue2D::Int(reader.int("Value"))),
            |config| SetParameter2D::of(SET_INT_2D, config),
        ),
        NativeTaskType::of_configured(
            SET_FLOAT_2D,
            &set_fields(&[BehaviorTaskField::float("Value", true, 0.0)]),
            |reader| set_config(reader, ParamValue2D::Float(reader.float("Value"))),
            |config| SetParameter2D::of(SET_FLOAT_2D, config),
        ),
        NativeTaskType::of_configured(
            FIRE_TRIGGER_2D,
            &[
                BehaviorTaskField::string("Parameter", true, None),
                target_field(),
                graph_2d_field(),
            ],
            |reader| TriggerConfig2D {
                parameter: parameter(reader),
                target: reader.identifier("Target"),
            },
            |config| {
                FireTrigger2D(Prepared2D::new(
                    FIRE_TRIGGER_2D,
                    config.target,
                    config.parameter.clone(),
                    AnimationParameterKind::Trigger,
                ))
            },
        ),
    ]
    .map(|declared| {
        declared
            .expect("the 2D parameter task types declare valid fields")
            .with_write::<Animator2D>()
    })
}

use crate::{ctx::ScriptCtx, registry::records::CallbackStatus};
use acacia_core::__private::sync::Mutex;
use acacia_ecs::Entity;
use acacia_scripting_core::StatusCode;
use alloc::{boxed::Box, sync::Arc};
use core::any::Any;
use core::fmt;

use super::{BehaviorFault, BehaviorPhase};

/// All state that survives a resume belongs to the implementing script component.
pub trait Behavior {
    fn resume(&mut self, context: &mut ScriptCtx<'_>, input: BehaviorInput) -> BehaviorStep;
}

/// What the step a behavior returned last produced, for the next one.
#[derive(Clone, Copy, Debug, Default)]
pub struct BehaviorInput {
    instantiated: Option<Result<Entity, InstantiateError>>,
}

impl BehaviorInput {
    /// The copy [`BehaviorStep::instantiate`] asked for, or why there is none;
    /// `None` after any other step.
    pub fn instantiated(&self) -> Option<Result<Entity, InstantiateError>> {
        self.instantiated
    }

    /// The input that carries how the clone of a prototype ended.
    pub(super) fn of_instantiation(cloned: Result<Entity, InstantiateError>) -> Self {
        Self {
            instantiated: Some(cloned),
        }
    }
}

/// Why a prototype was not copied.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum InstantiateError {
    /// The prototype is gone.
    PrototypeDead,
    /// The prototype, or a node under it, holds a component that cannot be copied.
    PrototypeNotCloneable,
}

impl InstantiateError {
    /// Why the clone check answered `status`, which is not `Ok`.
    pub(crate) fn of_status(status: StatusCode) -> Self {
        match status {
            StatusCode::EntityDead => Self::PrototypeDead,
            _ => Self::PrototypeNotCloneable,
        }
    }
}

impl fmt::Display for InstantiateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::PrototypeDead => "the prototype is gone",
            Self::PrototypeNotCloneable => "the prototype holds a component that cannot be copied",
        })
    }
}

impl core::error::Error for InstantiateError {}

type PredicateFn = dyn FnMut(&dyn Any, &ScriptCtx<'_>) -> Result<bool, BehaviorFault> + Send;

/// Type-erased predicate checked each frame for [`Wait::until`] and
/// [`Wait::during`].
#[derive(Clone)]
pub struct BehaviorPredicate {
    check: Arc<Mutex<Box<PredicateFn>>>,
}

impl BehaviorPredicate {
    fn new(predicate: impl FnMut(&dyn Any, &ScriptCtx<'_>) -> Result<bool, BehaviorFault> + Send + 'static) -> Self {
        Self {
            check: Arc::new(Mutex::new(Box::new(predicate))),
        }
    }

    pub(super) fn check(&self, state: &dyn Any, ctx: &ScriptCtx<'_>) -> Result<bool, BehaviorFault> {
        (self.check.lock())(state, ctx)
    }
}

impl fmt::Debug for BehaviorPredicate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BehaviorPredicate(..)")
    }
}

impl PartialEq for BehaviorPredicate {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.check, &other.check)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum WaitCondition {
    Seconds(f64),
    Phase(BehaviorPhase),
    Predicate(BehaviorPredicate),
}

/// What a behavior does after one call of [`Behavior::resume`].
#[derive(Clone, Debug)]
pub struct BehaviorStep(pub(super) StepKind);

#[derive(Clone, Debug)]
pub(super) enum StepKind {
    Continue,
    Wait(WaitCondition),
    Instantiate(Entity),
    Complete,
}

impl BehaviorStep {
    /// Resume again at once, in the same frame.
    pub const CONTINUE: Self = Self(StepKind::Continue);
    /// End the behavior.
    pub const COMPLETE: Self = Self(StepKind::Complete);

    /// Copy `prototype` with everything under it, then resume with the copy in
    /// [`BehaviorInput::instantiated`].
    pub fn instantiate(prototype: Entity) -> Self {
        Self(StepKind::Instantiate(prototype))
    }
}

/// The steps a behavior waits with, the twin of C# `Wait`.
#[derive(Debug)]
pub struct Wait;

impl Wait {
    /// Resume once `seconds` of game time have passed, in the next frame at
    /// the earliest.
    ///
    /// A negative or non-finite `seconds` is refused: the behavior ends with
    /// [`BehaviorFault::InvalidWait`], as the C# call throws.
    pub fn seconds(seconds: f32) -> BehaviorStep {
        BehaviorStep(StepKind::Wait(WaitCondition::Seconds(f64::from(seconds))))
    }

    /// Resume in the next frame.
    pub fn next_frame() -> BehaviorStep {
        BehaviorStep(StepKind::Wait(WaitCondition::Phase(BehaviorPhase::Update)))
    }

    /// Resume in the next fixed update.
    pub fn next_fixed_update() -> BehaviorStep {
        BehaviorStep(StepKind::Wait(WaitCondition::Phase(BehaviorPhase::FixedUpdate)))
    }

    /// Resume at the end of the frame, after every `LateUpdate`.
    pub fn end_of_frame() -> BehaviorStep {
        BehaviorStep(StepKind::Wait(WaitCondition::Phase(BehaviorPhase::EndOfFrame)))
    }

    /// Wait until `predicate` returns `true` for this behavior's state and
    /// script context. Resumes immediately when already `true`.
    pub fn until<T: 'static>(mut predicate: impl FnMut(&T, &ScriptCtx<'_>) -> bool + Send + 'static) -> BehaviorStep {
        BehaviorStep(StepKind::Wait(WaitCondition::Predicate(BehaviorPredicate::new(
            move |state, ctx| {
                let state = state.downcast_ref::<T>().ok_or(BehaviorFault::InvalidWait)?;
                super::containment::guard(|| predicate(state, ctx)).map_err(|()| BehaviorFault::Panicked)
            },
        ))))
    }

    /// Wait while `predicate` returns `true` for this behavior's state and
    /// script context. Resumes immediately when already `false`.
    pub fn during<T: 'static>(mut predicate: impl FnMut(&T, &ScriptCtx<'_>) -> bool + Send + 'static) -> BehaviorStep {
        Self::until(move |state: &T, ctx: &ScriptCtx<'_>| !predicate(state, ctx))
    }

    pub(crate) fn until_condition(mut predicate: impl FnMut() -> bool + Send + 'static) -> BehaviorStep {
        BehaviorStep(StepKind::Wait(WaitCondition::Predicate(BehaviorPredicate::new(
            move |_, _| super::containment::guard(&mut predicate).map_err(|()| BehaviorFault::Panicked),
        ))))
    }
}
pub type BehaviorThunk = fn(&mut dyn Any, &mut ScriptCtx<'_>, BehaviorInput) -> Result<BehaviorStep, CallbackStatus>;

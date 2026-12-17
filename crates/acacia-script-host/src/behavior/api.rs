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

#[derive(Clone, Copy, Debug, Default)]
pub struct BehaviorInput {
    pub instantiated: Option<Result<Entity, StatusCode>>,
}

type PredicateFn = dyn FnMut(&dyn Any, &ScriptCtx<'_>) -> Result<bool, BehaviorFault> + Send;

/// Type-erased predicate checked each frame for [`BehaviorStep::until`] and
/// [`BehaviorStep::during`].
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

#[derive(Clone, Debug)]
pub enum BehaviorStep {
    Continue,
    Wait(WaitCondition),
    Instantiate(Entity),
    Complete,
}
impl BehaviorStep {
    pub fn seconds(seconds: f32) -> Self {
        assert!(
            seconds.is_finite() && seconds >= 0.0,
            "behavior duration must be finite and non-negative"
        );
        Self::Wait(WaitCondition::Seconds(f64::from(seconds)))
    }
    pub fn next_frame() -> Self {
        Self::Wait(WaitCondition::Phase(BehaviorPhase::Update))
    }
    pub fn next_fixed_update() -> Self {
        Self::Wait(WaitCondition::Phase(BehaviorPhase::FixedUpdate))
    }
    pub fn end_of_frame() -> Self {
        Self::Wait(WaitCondition::Phase(BehaviorPhase::EndOfFrame))
    }
    /// Wait until `predicate` returns `true` for this behavior's state and
    /// script context. Resumes immediately when already `true`.
    pub fn until<T: 'static>(mut predicate: impl FnMut(&T, &ScriptCtx<'_>) -> bool + Send + 'static) -> Self {
        Self::Wait(WaitCondition::Predicate(BehaviorPredicate::new(move |state, ctx| {
            let state = state.downcast_ref::<T>().ok_or(BehaviorFault::InvalidWait)?;
            super::containment::guard(|| predicate(state, ctx)).map_err(|()| BehaviorFault::Panicked)
        })))
    }
    /// Wait while `predicate` returns `true` for this behavior's state and
    /// script context. Resumes immediately when already `false`.
    pub fn during<T: 'static>(mut predicate: impl FnMut(&T, &ScriptCtx<'_>) -> bool + Send + 'static) -> Self {
        Self::until(move |state: &T, ctx: &ScriptCtx<'_>| !predicate(state, ctx))
    }

    pub(crate) fn until_condition(mut predicate: impl FnMut() -> bool + Send + 'static) -> Self {
        Self::Wait(WaitCondition::Predicate(BehaviorPredicate::new(move |_, _| {
            super::containment::guard(&mut predicate).map_err(|()| BehaviorFault::Panicked)
        })))
    }
}
pub type BehaviorThunk = fn(&mut dyn Any, &mut ScriptCtx<'_>, BehaviorInput) -> Result<BehaviorStep, CallbackStatus>;

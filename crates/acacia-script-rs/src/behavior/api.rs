use crate::{CallbackStatus, ScriptCtx};
use acacia_ecs::Entity;
use acacia_scripting_core::StatusCode;
use core::any::Any;

use super::BehaviorPhase;

/// All state that survives a resume belongs to the implementing script component.
pub trait Behavior {
    fn resume(&mut self, context: &mut ScriptCtx<'_>, input: BehaviorInput) -> BehaviorStep;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BehaviorInput {
    pub instantiated: Option<Result<Entity, StatusCode>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WaitCondition {
    Seconds(f64),
    Phase(BehaviorPhase),
}

#[derive(Clone, Copy, Debug)]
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
}
pub type BehaviorThunk =
    fn(&mut dyn Any, &mut ScriptCtx<'_>, BehaviorInput) -> Result<BehaviorStep, CallbackStatus>;

use crate::behavior::{Behavior, BehaviorInput, BehaviorStep, BehaviorThunk};
use crate::export::Probe;
use crate::{ctx::ScriptCtx, registry::records::CallbackStatus};
use core::any::Any;

pub fn behavior_thunk<T: Behavior + 'static>(
    value: &mut dyn Any,
    ctx: &mut ScriptCtx<'_>,
    input: BehaviorInput,
) -> Result<BehaviorStep, CallbackStatus> {
    let value = value.downcast_mut::<T>().ok_or(CallbackStatus::FAULT)?;
    super::containment::guard(|| value.resume(ctx, input)).map_err(|_| CallbackStatus::FAULT)
}
pub trait BehaviorSlot {
    fn behavior_slot(&self) -> Option<BehaviorThunk>;
}
impl<T: Behavior + 'static> BehaviorSlot for Probe<T> {
    fn behavior_slot(&self) -> Option<BehaviorThunk> {
        Some(behavior_thunk::<T>)
    }
}
pub trait BehaviorSlotFallback {
    fn behavior_slot(&self) -> Option<BehaviorThunk>;
}
impl<T> BehaviorSlotFallback for &Probe<T> {
    fn behavior_slot(&self) -> Option<BehaviorThunk> {
        None
    }
}

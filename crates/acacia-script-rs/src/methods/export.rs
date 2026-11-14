use core::any::Any;

use crate::__private::{Probe, guard_entry_point};
use crate::methods::{MethodThunk, ScriptMethods};
use crate::{CallbackStatus, ScriptCtx};

pub trait MethodSlot {
    fn method_slot(&self) -> (&'static [&'static str], Option<MethodThunk>);
}

pub trait MethodSlotFallback {
    fn method_slot(&self) -> (&'static [&'static str], Option<MethodThunk>);
}

impl<T: ScriptMethods + 'static> MethodSlot for Probe<T> {
    fn method_slot(&self) -> (&'static [&'static str], Option<MethodThunk>) {
        (T::METHODS, Some(method_thunk::<T>))
    }
}

impl<T> MethodSlotFallback for &Probe<T> {
    fn method_slot(&self) -> (&'static [&'static str], Option<MethodThunk>) {
        (&[], None)
    }
}

fn method_thunk<T: ScriptMethods + 'static>(
    instance: &mut dyn Any,
    ctx: &mut ScriptCtx<'_>,
    method: &str,
) -> CallbackStatus {
    let Some(instance) = instance.downcast_mut::<T>() else {
        return CallbackStatus::FAULT;
    };
    match guard_entry_point("script method", || instance.invoke_method(ctx, method)) {
        Ok(true) => CallbackStatus::OK,
        _ => CallbackStatus::FAULT,
    }
}

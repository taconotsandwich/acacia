use alloc::vec::Vec;

use crate::{Resource, World};
use acacia_core::__private::panic::{AssertUnwindSafe, catch_unwind};

use super::FixedTimestep;

#[derive(Default)]
pub struct SchedulePanicCleanup {
    callbacks: Vec<fn(&mut World)>,
}

impl SchedulePanicCleanup {
    pub fn register(&mut self, callback: fn(&mut World)) {
        if !self
            .callbacks
            .iter()
            .any(|registered| core::ptr::fn_addr_eq(*registered, callback))
        {
            self.callbacks.push(callback);
        }
    }
}

impl Resource for SchedulePanicCleanup {}

pub(super) fn run(world: &mut World) {
    if let Some(mut fixed) = world.get_resource_mut::<FixedTimestep>() {
        fixed.in_fixed_update = false;
    }
    let callbacks = world
        .get_resource::<SchedulePanicCleanup>()
        .map(|cleanup| cleanup.callbacks.clone())
        .unwrap_or_default();
    for callback in callbacks {
        let _ = catch_unwind(AssertUnwindSafe(|| callback(world)));
    }
}

#[cfg(test)]
#[path = "../tests/schedule/panic_cleanup/mod.rs"]
#[cfg(feature = "std")]
mod tests;

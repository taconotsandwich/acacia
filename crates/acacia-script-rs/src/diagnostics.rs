#![cfg(feature = "std")]

use alloc::sync::{Arc, Weak};
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;
use std::sync::Mutex;

use acacia_ecs::{Entity, Resource, World, WorldAccess};
use acacia_scripting_core::time::TimeResource;

use crate::Callback;

#[derive(Clone, Copy, Debug)]
pub struct ScriptFault<'a> {
    pub script_name: &'a str,
    pub callback: Callback,
    pub entity: Entity,
    pub frame: Option<u64>,
    pub fixed_tick: Option<u64>,
    pub elapsed_secs: Option<f64>,
}

pub type ScriptFaultObserver = Arc<dyn Fn(ScriptFault<'_>) + Send + Sync>;

struct Registration {
    observer: ScriptFaultObserver,
}

#[derive(Default)]
struct FaultObservers {
    registrations: Mutex<Vec<Weak<Registration>>>,
}

impl Resource for FaultObservers {}

/// Retaining this guard installs the observer; dropping it restores the most
/// recent observer whose guard is still alive, including out-of-order drops.
pub struct FaultObserverGuard {
    _registration: Arc<Registration>,
}

pub fn install_fault_observer(
    world: &mut World,
    observer: ScriptFaultObserver,
) -> FaultObserverGuard {
    if world.get_resource::<FaultObservers>().is_none() {
        world.insert_resource(FaultObservers::default());
    }
    let observers = world.resource::<FaultObservers>();
    let mut registrations = observers
        .registrations
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    registrations.retain(|entry| entry.strong_count() > 0);
    let registration = Arc::new(Registration { observer });
    registrations.push(Arc::downgrade(&registration));
    FaultObserverGuard {
        _registration: registration,
    }
}

pub(crate) fn notify(
    world: WorldAccess<'_>,
    script_name: &str,
    callback: Callback,
    entity: Entity,
) {
    let observer = {
        let Some(observers) = world.world().get_resource::<FaultObservers>() else {
            return;
        };
        let registrations = observers
            .registrations
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        registrations.iter().rev().find_map(Weak::upgrade)
    };
    let Some(observer) = observer else {
        return;
    };
    let (frame, elapsed_secs) = world
        .world()
        .get_resource::<TimeResource>()
        .map(|time| (Some(time.frame_count), Some(time.elapsed)))
        .unwrap_or_default();
    let fault = ScriptFault {
        script_name,
        callback,
        entity,
        frame,
        fixed_tick: world
            .world()
            .get_resource::<acacia_ecs::FixedTimestep>()
            .map(|fixed| fixed.tick_count),
        elapsed_secs,
    };
    if catch_unwind(AssertUnwindSafe(|| (observer.observer)(fault))).is_err() {
        eprintln!("acacia-script-rs: script fault observer panicked; diagnostic observer failure was contained");
    }
}

#[cfg(test)]
#[path = "tests/diagnostics.rs"]
mod tests;

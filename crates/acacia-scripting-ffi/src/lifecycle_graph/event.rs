use acacia_ecs::World;
use acacia_scripting_core::managed_dispatch::{
    ActiveManagedDispatchSerial, DispatchControlBatch, dispatch_controls,
    dispatch_or_defer_controls,
};
use acacia_scripting_core::script_packet::{DispatchLifecycleEntry, ScriptDispatchControl};

use super::event_schedule::{run_lifecycle_event_graph, run_serial_lifecycle_control_graph};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ManagedLifecycleEvent {
    pub(crate) control: ScriptDispatchControl,
    pub(crate) entry: DispatchLifecycleEntry,
}

impl ManagedLifecycleEvent {
    pub(crate) const fn new(control: ScriptDispatchControl, entry: DispatchLifecycleEntry) -> Self {
        Self { control, entry }
    }
}

#[derive(Default)]
pub(crate) struct ManagedLifecycleEventWave {
    events: Vec<ManagedLifecycleEvent>,
}

impl ManagedLifecycleEventWave {
    pub(crate) fn new(events: Vec<ManagedLifecycleEvent>) -> Self {
        Self { events }
    }

    pub(crate) fn single(control: ScriptDispatchControl, entry: DispatchLifecycleEntry) -> Self {
        Self::new(vec![ManagedLifecycleEvent::new(control, entry)])
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub(crate) fn events(&self) -> &[ManagedLifecycleEvent] {
        &self.events
    }
}

pub(crate) fn dispatch_lifecycle_event_waves(
    world: &mut World,
    waves: &[ManagedLifecycleEventWave],
) -> bool {
    dispatch_lifecycle_transition(world, Vec::new(), waves)
}

pub(crate) fn dispatch_lifecycle_transition(
    world: &mut World,
    mut leading_controls: Vec<DispatchControlBatch>,
    waves: &[ManagedLifecycleEventWave],
) -> bool {
    if world
        .get_resource::<ActiveManagedDispatchSerial>()
        .is_some()
    {
        leading_controls.extend(serial_controls(waves));
        return dispatch_or_defer_controls(world, leading_controls);
    }
    if waves.iter().all(ManagedLifecycleEventWave::is_empty) {
        return dispatch_controls(world, &leading_controls);
    }
    let leading_dispatched = dispatch_controls(world, &leading_controls);
    run_lifecycle_event_graph(world, waves) || leading_dispatched
}

pub(crate) fn dispatch_lifecycle_teardown(
    world: &mut World,
    disable: Vec<DispatchLifecycleEntry>,
    destroy: Vec<DispatchLifecycleEntry>,
) -> bool {
    if destroy.is_empty() {
        return false;
    }
    let mut controls = Vec::with_capacity(2);
    if !disable.is_empty() {
        controls.push(DispatchControlBatch::Lifecycle {
            control: ScriptDispatchControl::Disable,
            entries: disable,
        });
    }
    controls.push(DispatchControlBatch::Lifecycle {
        control: ScriptDispatchControl::Destroy,
        entries: destroy,
    });
    assert!(
        world
            .get_resource::<ActiveManagedDispatchSerial>()
            .is_none(),
        "managed lifecycle teardown cannot remove storage during an active callback dispatch"
    );
    run_serial_lifecycle_control_graph(world, controls)
}

fn serial_controls(waves: &[ManagedLifecycleEventWave]) -> Vec<DispatchControlBatch> {
    let mut controls = Vec::new();
    for event in waves.iter().flat_map(ManagedLifecycleEventWave::events) {
        match controls.last_mut() {
            Some(DispatchControlBatch::Lifecycle { control, entries })
                if *control == event.control =>
            {
                entries.push(event.entry);
            }
            _ => controls.push(DispatchControlBatch::Lifecycle {
                control: event.control,
                entries: vec![event.entry],
            }),
        }
    }
    controls
}

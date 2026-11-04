use crate::{TweenDispatchReport, TweenError};
use acacia_ecs::{Resource, World};

#[derive(Default)]
struct ResetState {
    active: bool,
}
impl Resource for ResetState {}

pub(crate) fn is_resetting(world: &mut World) -> bool {
    world
        .get_resource_mut::<ResetState>()
        .is_some_and(|state| state.active)
}

pub(crate) fn ensure_creation_allowed(world: &mut World) -> Result<(), TweenError> {
    if is_resetting(world) {
        Err(TweenError::SessionResetInProgress)
    } else {
        Ok(())
    }
}

pub(crate) fn begin_reset(world: &mut World) -> bool {
    if world.get_resource::<ResetState>().is_none() {
        world.insert_resource(ResetState::default());
    }
    let state = world
        .get_resource_mut::<ResetState>()
        .expect("reset state installed");
    if state.active {
        return false;
    }
    state.active = true;
    if let Some(runtime) = world.get_resource_mut::<super::TweenRuntime>() {
        runtime.resetting = true;
    }
    // Undelivered runtime setters belong to the ending session. Preview's
    // restoration writes still reach their destinations through the same drain.
    if let Some(outputs) = world.get_resource_mut::<crate::output::OutputQueue>() {
        outputs.reset_playbacks();
    }
    super::preview::restore_all(world);
    crate::lifecycle::reset(world);
    super::retire_session(world);
    if let Some(runtime) = world.get_resource_mut::<super::TweenRuntime>() {
        runtime.storage.trim();
    }
    true
}

pub(crate) fn end_reset(world: &mut World) {
    if let Some(state) = world.get_resource_mut::<ResetState>() {
        state.active = false;
    }
    if let Some(runtime) = world.get_resource_mut::<super::TweenRuntime>() {
        runtime.resetting = false;
    }
}

pub(crate) fn drain_reset(world: &mut World) -> TweenDispatchReport {
    let mut report = TweenDispatchReport::default();
    if world
        .get_resource::<ResetState>()
        .is_some_and(|state| state.active)
    {
        super::dispatch_mode(world, &mut report, true);
    }
    report
}

pub(crate) fn reset(world: &mut World) -> TweenDispatchReport {
    if !begin_reset(world) {
        return TweenDispatchReport::default();
    }
    let report = drain_reset(world);
    end_reset(world);
    report
}

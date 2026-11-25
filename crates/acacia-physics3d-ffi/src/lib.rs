mod component_probe;
mod dispatch;

pub fn register() {
    struct Package;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(
        component_probe::exists,
    );
    acacia_scripting_ffi::ffi::collision_events::dispatch::register_collision_dispatch::<Package>(
        acacia_scripting_ffi::ffi::collision_events::dispatch::CollisionDispatchHooks {
            collision_3d: Some(dispatch::dispatch_collision_events_3d),
            trigger_3d: Some(dispatch::dispatch_trigger_events_3d),
            ..Default::default()
        },
    );
}

#[cfg(test)]
#[path = "tests/component_probe.rs"]
mod component_probe_tests;

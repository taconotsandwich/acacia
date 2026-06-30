use acacia_app::app::App;
use acacia_app::plugin::Plugin;
use acacia_ecs::tags::LayerNames;
#[cfg(not(feature = "acacia-render2d"))]
use acacia_ecs::Phase;
#[cfg(feature = "acacia-render2d")]
use acacia_ecs::Phase;

#[cfg(feature = "acacia-render2d")]
#[path = "plugin/camera2d.rs"]
mod camera2d;

use crate::systems::{
    script_active_transitions, script_fixed_update, script_late_update, script_swap_events,
    script_update, ScriptActiveStates,
};
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::time::TimeResource;

/// The scripting plugin. Registers the `ScriptDispatcher` resource and wires
/// dispatch systems into the scheduler for each lifecycle phase.
///
/// Lifecycle mapping (the engine has no `Startup` phase):
/// - `Phase::Update`      -> `on_start` (unstarted scripts only) + `on_update`
/// - `Phase::FixedUpdate` -> `on_fixed_update`
/// - `Phase::LateUpdate`  -> `on_late_update`
///
/// `on_destroy` is called by the caller that despawns the entity; there is no
/// dedicated scheduler phase for destruction.
pub struct ScriptingPlugin;

impl Plugin for ScriptingPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(feature = "acacia-render2d")]
        camera2d::install_projection_adapters();

        app.add_resource(ScriptDispatcher::new());
        if app.world.get_resource::<TimeResource>().is_none() {
            app.add_resource(TimeResource::default());
        }
        if app.world.get_resource::<LayerNames>().is_none() {
            app.add_resource(LayerNames::default());
        }
        if app.world.get_resource::<ScriptActiveStates>().is_none() {
            app.add_resource(ScriptActiveStates::default());
        }

        app.add_exclusive_system(Phase::EarlyUpdate, |world| {
            let Some(app_time) = world.get_resource::<acacia_app::Time>() else {
                return;
            };
            let delta_time = app_time.delta_secs();
            let elapsed = app_time.total_secs();
            let frame_count = app_time.frame_count();
            let fixed_delta_time = world.resource::<TimeResource>().fixed_delta_time;
            let scale = world.resource::<TimeResource>().scale;
            let time = world.resource_mut::<TimeResource>();
            time.delta_time = delta_time * scale;
            time.elapsed = elapsed;
            time.frame_count = frame_count;
            time.fixed_delta_time = fixed_delta_time;
        });

        app.add_exclusive_system(Phase::EarlyUpdate, |world| {
            script_swap_events(world);
        });

        app.add_exclusive_system(Phase::EarlyUpdate, |world| {
            script_active_transitions(world);
        });

        app.add_exclusive_system(Phase::Update, |world| {
            let has_start = world.resource::<ScriptDispatcher>().on_start.is_some();
            let has_update = world.resource::<ScriptDispatcher>().on_update.is_some();
            if has_start || has_update {
                let dt = world.resource::<TimeResource>().delta_time;
                script_update(world, dt);
            }
        });

        app.add_exclusive_system(Phase::FixedUpdate, |world| {
            let has_fixed = world
                .resource::<ScriptDispatcher>()
                .on_fixed_update
                .is_some();
            if has_fixed {
                let fdt = world.resource::<TimeResource>().fixed_delta_time;
                script_fixed_update(world, fdt);
            }
        });

        app.add_exclusive_system(Phase::LateUpdate, |world| {
            let has_late = world
                .resource::<ScriptDispatcher>()
                .on_late_update
                .is_some();
            if has_late {
                let dt = world.resource::<TimeResource>().delta_time;
                script_late_update(world, dt);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_app::app::App;

    #[test]
    fn plugin_registers_dispatcher_resource() {
        let mut app = App::new();
        app.add_plugin(ScriptingPlugin);
        let dispatcher = app.world.get_resource::<ScriptDispatcher>();
        assert!(
            dispatcher.is_some(),
            "ScriptDispatcher must be registered by ScriptingPlugin"
        );
    }

    #[test]
    fn plugin_dispatcher_starts_with_no_callbacks() {
        let mut app = App::new();
        app.add_plugin(ScriptingPlugin);
        let dispatcher = app.world.resource::<ScriptDispatcher>();
        assert!(dispatcher.on_start.is_none());
        assert!(dispatcher.on_update.is_none());
        assert!(dispatcher.on_fixed_update.is_none());
        assert!(dispatcher.on_late_update.is_none());
        assert!(dispatcher.on_destroy.is_none());
    }
}

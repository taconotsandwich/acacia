use acacia_app::App;
use acacia_ecs::Phase;
use acacia_ecs::World;
use acacia_scripting_core::script_packet::ScriptDispatchControl;
fn install_input_schedule(app: &mut App) {
    app.add_exclusive_system_to_set(
        Phase::EarlyUpdate,
        "script_input_providers",
        acacia_scripting_ffi::systems::sequential::script_input_providers,
    );
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, "script_input_providers", "input_poll");
    // InputPlugin orders its poll before this pump, so action callbacks
    // run after the poll and before Update. Scheme changes still reach
    // the next frame's dispatch: the drain takes only earlier frames.
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, "input_poll", "script_active_transitions");
}

/// Run the managed `FixedStep` input handlers once per fixed step, before the
/// managed fixed updates. Each handler holds a fixed reader, so a world
/// without readers has no handler and sends nothing.
#[cfg(feature = "input-maps")]
fn dispatch_input_fixed_step(world: &mut World) {
    if !world
        .get_resource::<acacia_input::Input>()
        .as_deref()
        .is_some_and(|input| acacia_input::engine::InputState::of(input).has_fixed_readers())
    {
        return;
    }
    acacia_scripting_ffi::systems::sequential::dispatch_global_control(world, ScriptDispatchControl::InputFixedStep);
}

/// Poll the managed input providers once per frame, before the native poll.
/// Each provider holds an open native context, so a world without one sends
/// nothing. The host's input feature is compile-time and a managed build's
/// packages are per project: a build without input opens no context.
fn dispatch_input_providers(world: &mut World) {
    if !crate::providers::has_open_provider_contexts(world) {
        return;
    }
    acacia_scripting_ffi::systems::sequential::dispatch_global_control(world, ScriptDispatchControl::InputProviders);
}

pub(crate) fn register() {
    struct Input;
    acacia_scripting_core::requested_assets::register::<Input>(&[
        "acacia.input.inputactionmap",
        "acacia.input.inputsettings",
    ]);
    acacia_scripting_ffi::package_hooks::register_schedule_hooks::<Input>(
        acacia_scripting_ffi::package_hooks::ScheduleHooks {
            after_transitions: Some(install_input_schedule),
            ..Default::default()
        },
    );
    acacia_scripting_ffi::package_hooks::register_system_hooks::<Input>(
        acacia_scripting_ffi::package_hooks::SystemHooks {
            #[cfg(feature = "input-maps")]
            fixed_step: Some(dispatch_input_fixed_step),
            #[cfg(not(feature = "input-maps"))]
            fixed_step: None,
            input_providers: Some(dispatch_input_providers),
        },
    );
    #[cfg(feature = "input-maps")]
    crate::data_asset::register();
}

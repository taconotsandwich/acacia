//! Application-signal dispatch on the managed path: who receives a signal, and
//! how often the host raises one.
//!
//! The first group drives [`script_application_signal`] directly, so the
//! recipient set and the single crossing are visible without a schedule. The
//! second group runs a real `App` through [`ScriptingPlugin`], which is where
//! the edge detection lives: it is the schedule, not the dispatch, that decides
//! a signal is owed at all.

use acacia_app::{App, AppExit, ApplicationFocus, ApplicationLifecycle, MinimalPlugins};

use crate::ScriptingPlugin;

use super::fixtures::*;
use super::*;

const QUIT: u16 = CallbackMask::CB_APPLICATION_QUIT;
const GAINED: u16 = CallbackMask::CB_APPLICATION_FOCUS_GAINED;
const LOST: u16 = CallbackMask::CB_APPLICATION_FOCUS_LOST;
const SUSPENDED: u16 = CallbackMask::CB_APPLICATION_SUSPENDED;
const RESUMED: u16 = CallbackMask::CB_APPLICATION_RESUMED;
const LOW_MEMORY: u16 = CallbackMask::CB_LOW_MEMORY;

/// Register one script type and attach one instance of it.
fn add_signal_script(
    world: &mut World,
    entity: Entity,
    script_type_id: ScriptTypeId,
    gc_handle: u64,
    mask_bits: u16,
    started: bool,
    enabled: bool,
) {
    let mask = CallbackMask(mask_bits);
    register_script_type(world, script_type_id, "Signal", mask);
    add_script(world, entity, script_type_id, gc_handle, mask, started, enabled);
}

#[test]
fn a_signal_reaches_every_started_script_that_opted_in() {
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let first = world.spawn();
    let second = world.spawn();
    let bystander = world.spawn();
    add_signal_script(
        &mut world,
        first,
        ScriptTypeId::from_raw_unchecked(90),
        900,
        QUIT,
        true,
        true,
    );
    add_signal_script(
        &mut world,
        second,
        ScriptTypeId::from_raw_unchecked(91),
        910,
        QUIT,
        true,
        true,
    );
    add_signal_script(
        &mut world,
        bystander,
        ScriptTypeId::from_raw_unchecked(92),
        920,
        CallbackMask::CB_UPDATE,
        true,
        true,
    );

    script_application_signal(&mut world, ScriptDispatchControl::ApplicationQuit, QUIT);

    assert_eq!(
        signal_calls(),
        vec![
            (ScriptDispatchControl::ApplicationQuit, 900),
            (ScriptDispatchControl::ApplicationQuit, 910),
        ],
        "only the scripts whose mask carries the bit are told"
    );
    assert_eq!(
        control_order(),
        vec![ScriptDispatchControl::ApplicationQuit],
        "the whole fan-out is one managed crossing"
    );
}

#[test]
fn a_signal_skips_unstarted_and_disabled_scripts() {
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let live = world.spawn();
    let unstarted = world.spawn();
    let disabled = world.spawn();
    add_signal_script(
        &mut world,
        live,
        ScriptTypeId::from_raw_unchecked(93),
        930,
        GAINED,
        true,
        true,
    );
    add_signal_script(
        &mut world,
        unstarted,
        ScriptTypeId::from_raw_unchecked(94),
        940,
        GAINED,
        false,
        true,
    );
    add_signal_script(
        &mut world,
        disabled,
        ScriptTypeId::from_raw_unchecked(95),
        950,
        GAINED,
        true,
        false,
    );

    script_application_signal(&mut world, ScriptDispatchControl::ApplicationFocusGained, GAINED);

    assert_eq!(
        signal_calls(),
        vec![(ScriptDispatchControl::ApplicationFocusGained, 930)]
    );
}

#[test]
fn a_signal_with_no_recipient_makes_no_crossing() {
    reset_counts();

    let mut world = setup_world_with_dispatcher();
    let entity = world.spawn();
    add_signal_script(
        &mut world,
        entity,
        ScriptTypeId::from_raw_unchecked(96),
        960,
        LOST,
        true,
        true,
    );

    script_application_signal(&mut world, ScriptDispatchControl::ApplicationQuit, QUIT);

    assert!(signal_calls().is_empty());
    assert!(
        control_order().is_empty(),
        "an empty batch must not reach the managed side at all"
    );
}

/// An `App` with the scripting plugin, the mock managed dispatcher, and one
/// script that has opted into every application callback.
fn app_with_signal_script(gc_handle: u64) -> App {
    install_counting_hooks();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(ScriptingPlugin);
    app.world.resource_mut::<ScriptDispatcher>().dispatch_packet = Some(mock_dispatch_packet);
    let entity = app.world.spawn();
    add_signal_script(
        &mut app.world,
        entity,
        ScriptTypeId::from_raw_unchecked(97),
        gc_handle,
        QUIT | GAINED | LOST | SUSPENDED | RESUMED | LOW_MEMORY,
        true,
        true,
    );
    app
}

#[test]
fn quit_fires_once_however_often_exit_is_requested() {
    reset_counts();

    let mut app = app_with_signal_script(970);
    let exit = app.world.resource::<AppExit>().clone();

    app.update();
    assert!(signal_calls().is_empty(), "no exit requested yet");

    exit.request();
    exit.request_with_code(3);
    app.update();
    exit.request();
    app.update();
    app.update();

    assert_eq!(
        signal_calls(),
        vec![(ScriptDispatchControl::ApplicationQuit, 970)],
        "quit is delivered exactly once, however often exit is requested"
    );
}

#[test]
fn focus_signals_follow_the_edges_of_application_focus() {
    reset_counts();

    let mut app = app_with_signal_script(980);

    app.update();
    assert!(signal_calls().is_empty(), "a headless app never held focus");

    app.world.resource_mut::<ApplicationFocus>().set_focused(true);
    app.update();
    app.update();
    assert_eq!(
        signal_calls(),
        vec![(ScriptDispatchControl::ApplicationFocusGained, 980)],
        "gained fires on the zero-to-focused edge, once"
    );

    app.world.resource_mut::<ApplicationFocus>().set_focused(false);
    app.update();
    app.update();
    assert_eq!(
        signal_calls(),
        vec![
            (ScriptDispatchControl::ApplicationFocusGained, 980),
            (ScriptDispatchControl::ApplicationFocusLost, 980),
        ],
        "lost fires on the focused-to-zero edge, once"
    );
}

#[test]
fn suspend_signals_follow_the_platform_and_come_after_the_focus_loss() {
    reset_counts();

    let mut app = app_with_signal_script(990);
    app.world.resource_mut::<ApplicationFocus>().set_focused(true);
    app.update();

    app.world.resource_mut::<ApplicationFocus>().set_focused(false);
    app.world.resource_mut::<ApplicationLifecycle>().set_suspended(true);
    app.update();
    app.update();
    app.world.resource_mut::<ApplicationLifecycle>().set_suspended(false);
    app.world.resource_mut::<ApplicationFocus>().set_focused(true);
    app.update();
    app.update();

    assert_eq!(
        signal_calls(),
        vec![
            (ScriptDispatchControl::ApplicationFocusGained, 990),
            (ScriptDispatchControl::ApplicationFocusLost, 990),
            (ScriptDispatchControl::ApplicationSuspended, 990),
            (ScriptDispatchControl::ApplicationResumed, 990),
            (ScriptDispatchControl::ApplicationFocusGained, 990),
        ],
        "focus is lost before the suspension and gained after the resume, each once"
    );
}

#[test]
fn low_memory_fires_once_per_frame_that_saw_a_warning() {
    reset_counts();

    let mut app = app_with_signal_script(1000);
    app.update();

    app.world.resource_mut::<ApplicationLifecycle>().warn_low_memory();
    app.world.resource_mut::<ApplicationLifecycle>().warn_low_memory();
    app.update();
    app.update();
    app.world.resource_mut::<ApplicationLifecycle>().warn_low_memory();
    app.update();

    assert_eq!(
        signal_calls(),
        vec![
            (ScriptDispatchControl::LowMemory, 1000),
            (ScriptDispatchControl::LowMemory, 1000),
        ],
        "two warnings in one frame are one signal, and a later warning is another"
    );
}

#[test]
fn suspend_signal_reaches_managed_scripts_on_an_unrendered_frame_and_not_again_on_the_next_rendered_frame() {
    reset_counts();

    let mut app = app_with_signal_script(1010);
    app.update();

    app.world.resource_mut::<ApplicationLifecycle>().set_suspended(true);
    app.run_frame(acacia_ecs::FrameExecution::UpdateOnly);
    assert!(
        signal_calls().is_empty(),
        "signals must wait until frame end on an unrendered frame"
    );

    app.end_unrendered_frame();
    assert_eq!(
        signal_calls(),
        vec![(ScriptDispatchControl::ApplicationSuspended, 1010)],
        "suspend must reach C# scripts on the unrendered frame"
    );

    app.update();
    assert_eq!(
        signal_calls(),
        vec![(ScriptDispatchControl::ApplicationSuspended, 1010)],
        "the next rendered frame must not deliver suspend a second time"
    );

    app.world.resource_mut::<ApplicationLifecycle>().set_suspended(false);
    app.run_frame(acacia_ecs::FrameExecution::UpdateOnly);
    app.end_unrendered_frame();
    assert_eq!(
        signal_calls(),
        vec![
            (ScriptDispatchControl::ApplicationSuspended, 1010),
            (ScriptDispatchControl::ApplicationResumed, 1010),
        ],
        "resume must also reach C# scripts on an unrendered frame"
    );

    app.update();
    assert_eq!(signal_calls().len(), 2);
}

#[test]
fn rendered_frame_runs_managed_application_signals_before_later_post_render_sets() {
    use acacia_ecs::{Phase, Resource};

    struct SignalsSeenInAfterSet(usize);
    impl Resource for SignalsSeenInAfterSet {}

    reset_counts();
    let mut app = app_with_signal_script(1020);
    app.world.insert_resource(SignalsSeenInAfterSet(0));
    app.add_exclusive_system_to_set(Phase::PostRender, "after_signals_probe", |world| {
        world.resource_mut::<SignalsSeenInAfterSet>().0 = signal_calls().len();
    });
    app.schedule
        .configure_set_order(Phase::PostRender, "script_application_signals", "after_signals_probe");

    app.update();
    app.world.resource_mut::<ApplicationLifecycle>().set_suspended(true);
    app.update();

    assert_eq!(
        app.world.resource::<SignalsSeenInAfterSet>().0,
        1,
        "script_application_signals must run before sets ordered after it in PostRender"
    );
}

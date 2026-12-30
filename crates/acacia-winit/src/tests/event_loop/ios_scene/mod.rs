use super::*;

#[test]
fn new_scene_attachment_activates_only_the_designated_key_window() {
    assert_eq!(
        WindowAttachment::for_scene(false, true),
        WindowAttachment::KeyAndVisible
    );
    assert_eq!(WindowAttachment::for_scene(false, false), WindowAttachment::Visible);
}

#[test]
fn repeated_attachment_and_foreground_resume_preserve_native_key_status() {
    for make_key in [false, true] {
        assert_eq!(WindowAttachment::for_scene(true, make_key), WindowAttachment::Unchanged);
    }
}

fn connected(generation: u64, active: bool) -> SceneState {
    SceneState {
        connection: Some(generation),
        active,
        surface_epoch: 0,
    }
}

#[test]
fn first_activation_and_repeated_notifications_do_not_duplicate_startup() {
    let mut state = SceneState::default();
    assert_eq!(state.transition_to(connected(1, false)), Transition::default());
    assert_eq!(
        state.transition_to(connected(1, true)),
        Transition {
            resume: true,
            ..Default::default()
        }
    );
    assert_eq!(state.transition_to(connected(1, true)), Transition::default());
}

#[test]
fn background_foreground_preserves_the_connection() {
    let mut state = connected(1, true);
    assert_eq!(
        state.transition_to(connected(1, false)),
        Transition {
            suspend: true,
            ..Default::default()
        }
    );
    assert_eq!(state.transition_to(connected(1, false)), Transition::default());
    assert_eq!(
        state.transition_to(connected(1, true)),
        Transition {
            resume: true,
            ..Default::default()
        }
    );
}

#[test]
fn reconnect_releases_old_surface_even_if_intermediate_callbacks_coalesce() {
    let mut state = connected(1, true);
    assert_eq!(
        state.transition_to(connected(2, true)),
        Transition {
            detach: true,
            suspend: true,
            resume: true
        }
    );
    assert_eq!(state.transition_to(connected(2, true)), Transition::default());
}

#[test]
fn disconnect_before_activation_never_starts_rendering() {
    let mut state = connected(1, false);
    assert_eq!(
        state.transition_to(SceneState::default()),
        Transition {
            detach: true,
            ..Default::default()
        }
    );
    assert_eq!(state.transition_to(SceneState::default()), Transition::default());
}

#[test]
fn coalesced_background_resume_still_rebuilds_the_surface() {
    let mut state = connected(1, true);
    let next = SceneState {
        surface_epoch: 1,
        ..state
    };
    assert_eq!(
        state.transition_to(next),
        Transition {
            detach: false,
            suspend: true,
            resume: true,
        }
    );
    assert_eq!(state.transition_to(next), Transition::default());
}

#[test]
fn activation_restores_focus_without_a_key_window_change() {
    use acacia_window::{PRIMARY_WINDOW_ID, WindowEventKind, WindowInputFrame};

    let mut state = connected(1, true);
    let mut input = WindowInputFrame::new(PRIMARY_WINDOW_ID);
    input.ingest(&WindowEventKind::KeyboardInput {
        control_path: "Keyboard/Space".into(),
        pressed: true,
    });

    state.transition_to(connected(1, false));
    input.ingest(&WindowEventKind::Focused(state.window_focused(true)));
    assert!(!input.focused());
    assert!(!input.is_key_held("Keyboard/Space"));

    // UIKit can retain the same key window throughout the interruption.
    // Activation itself must publish focus, without another native event.
    state.transition_to(connected(1, true));
    input.ingest(&WindowEventKind::Focused(state.window_focused(true)));
    assert!(input.focused());
    assert!(input.focus_lost());
    assert!(!input.is_key_held("Keyboard/Space"));
    input.begin_frame();
    assert!(input.focused());
    assert!(!input.focus_lost());
}

#[test]
fn key_window_notifications_cannot_focus_an_inactive_or_disconnected_scene() {
    for scene in [SceneState::default(), connected(1, false)] {
        assert!(!scene.window_focused(true));
        assert!(!scene.window_focused(false));
    }
}

#[test]
fn activation_focuses_only_the_actual_key_window() {
    let active = connected(1, true);
    assert!(active.window_focused(true));
    assert!(!active.window_focused(false));
}

#[test]
fn suspend_while_scene_is_not_ready_delivers_immediately() {
    let mut gate = IosLifecycleGate::default();

    // Scene deactivated before suspended() arrived (standard UIKit sequence).
    let synced = connected(1, true);
    let live = connected(1, false);
    assert!(!synced.is_ready(live));
    assert_eq!(
        gate.on_suspended(synced.is_ready(live), live.active),
        IosLifecycleDelivery::DeliverNow {
            sync_inactive_scene: true
        }
    );
    // Already delivered: about_to_wait sleeps cleanly without looping.
    assert_eq!(
        gate.on_about_to_wait(live.is_ready(live), live.active),
        IosLifecycleDelivery::DeferToLoop
    );

    // Scene disconnected or never connected: still delivers immediately.
    let empty = SceneState::default();
    assert_eq!(
        gate.on_suspended(empty.is_ready(empty), empty.active),
        IosLifecycleDelivery::DeliverNow {
            sync_inactive_scene: true
        }
    );

    // Scene already active in UIKit while local state has not synced yet:
    // delivers immediately without running an inactive-scene teardown.
    let unsynced = SceneState::default();
    let active = connected(1, true);
    assert!(!unsynced.is_ready(active));
    assert_eq!(
        gate.on_suspended(unsynced.is_ready(active), active.active),
        IosLifecycleDelivery::DeliverNow {
            sync_inactive_scene: false
        }
    );
}

#[test]
fn suspend_while_scene_ready_flushes_if_scene_deactivates_before_update() {
    let mut gate = IosLifecycleGate::default();
    let active = connected(1, true);
    let inactive = connected(1, false);

    assert_eq!(
        gate.on_suspended(active.is_ready(active), active.active),
        IosLifecycleDelivery::DeferToLoop
    );
    // Scene deactivates before the next update runs: about_to_wait flushes it.
    assert_eq!(
        gate.on_about_to_wait(active.is_ready(inactive), inactive.active),
        IosLifecycleDelivery::DeliverNow {
            sync_inactive_scene: true
        }
    );
    // A second about_to_wait does not re-run.
    assert_eq!(
        gate.on_about_to_wait(inactive.is_ready(inactive), inactive.active),
        IosLifecycleDelivery::DeferToLoop
    );

    // If a normal foreground update runs first, the pending flag clears.
    assert_eq!(
        gate.on_suspended(active.is_ready(active), active.active),
        IosLifecycleDelivery::DeferToLoop
    );
    gate.on_update_ran();
    assert_eq!(
        gate.on_about_to_wait(active.is_ready(inactive), inactive.active),
        IosLifecycleDelivery::DeferToLoop
    );
}

#[test]
fn memory_warning_while_scene_not_ready_delivers_and_survives_resume_clear() {
    let mut gate = IosLifecycleGate::default();
    let active = connected(1, true);
    let inactive = connected(1, false);

    assert_eq!(
        gate.on_memory_warning(inactive.is_ready(inactive), inactive.active),
        IosLifecycleDelivery::DeliverNow {
            sync_inactive_scene: true
        }
    );

    // Both suspend and memory warning arrive while active; resume cancels the
    // pending suspend, while the memory warning still flushes if the scene
    // deactivates before an update runs.
    assert_eq!(
        gate.on_suspended(active.is_ready(active), active.active),
        IosLifecycleDelivery::DeferToLoop
    );
    assert_eq!(
        gate.on_memory_warning(active.is_ready(active), active.active),
        IosLifecycleDelivery::DeferToLoop
    );
    gate.on_resumed();
    assert_eq!(
        gate.on_about_to_wait(active.is_ready(inactive), inactive.active),
        IosLifecycleDelivery::DeliverNow {
            sync_inactive_scene: true
        }
    );

    // A pending suspend alone cleared by resume does not flush later.
    assert_eq!(
        gate.on_suspended(active.is_ready(active), active.active),
        IosLifecycleDelivery::DeferToLoop
    );
    gate.on_resumed();
    assert_eq!(
        gate.on_about_to_wait(active.is_ready(inactive), inactive.active),
        IosLifecycleDelivery::DeferToLoop
    );
}

#[test]
fn unrendered_lifecycle_step_delivers_suspend_without_rendering_or_dropping_render_demand() {
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use acacia_app::script::{ApplicationFocusEvent, ApplicationLowMemoryEvent, ApplicationSuspendEvent};
    use acacia_app::{
        App, ApplicationFocus, ApplicationLifecycle, ApplicationSignal, ApplicationSignalCursor, FrameDemand,
        FrameRenderMode, FrameUpdateMode, MinimalPlugins,
    };
    use acacia_ecs::{Phase, Resource};
    use acacia_window::{PRIMARY_WINDOW_ID, WindowState, Windows};

    use super::super::app_state::{report_application_lifecycle, run_unrendered_lifecycle_step};
    use super::super::surface_work::SurfaceWork;

    #[derive(Default)]
    struct RecordedSignals {
        cursor: ApplicationSignalCursor,
        seen: Vec<ApplicationSignal>,
    }
    impl Resource for RecordedSignals {}

    fn poll_recorded_signals(world: &mut acacia_ecs::World) {
        let mut cursor = world.resource::<RecordedSignals>().cursor;
        let polled = cursor.poll_world(world);
        let mut recorded = world.resource_mut::<RecordedSignals>();
        recorded.cursor = cursor;
        recorded.seen.extend(polled.into_iter().flatten());
    }

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
    app.add_resource(demand.clone());
    app.add_resource(ApplicationFocus::default());
    app.add_resource(ApplicationLifecycle::default());
    app.add_resource(RecordedSignals::default());
    app.add_resource(WindowState {
        resized: true,
        ..Default::default()
    });
    app.add_resource(Windows::from_primary(WindowState {
        resized: true,
        ..Default::default()
    }));
    app.schedule.add_frame_end_system(poll_recorded_signals);

    let render_runs = Arc::new(AtomicUsize::new(0));
    let render_counter = Arc::clone(&render_runs);
    app.add_exclusive_system(Phase::Render, move |_| {
        render_counter.fetch_add(1, Ordering::Relaxed);
    });

    // Baseline frame: app is focused and running.
    app.world.resource_mut::<ApplicationFocus>().set_focused(true);
    app.update();
    assert_eq!(render_runs.load(Ordering::Relaxed), 1);
    assert_eq!(
        app.world.resource::<RecordedSignals>().seen,
        [ApplicationSignal::FocusGained]
    );

    // Case 1: no windows opened yet; pending render demand stays armed on FrameDemand.
    demand.request_frame();
    app.world.resource_mut::<ApplicationFocus>().set_focused(false);
    report_application_lifecycle(&mut app.world, |lifecycle| lifecycle.set_suspended(true));
    let mut empty_surfaces = BTreeMap::new();
    run_unrendered_lifecycle_step(&mut app, false, &mut empty_surfaces);

    assert_eq!(
        render_runs.load(Ordering::Relaxed),
        1,
        "an unrendered lifecycle step must never run Phase::Render"
    );
    assert!(
        demand.has_render_work(),
        "render demand must survive when no window surface exists yet"
    );
    assert!(
        !demand.has_update_work(),
        "update demand was consumed by the lifecycle step"
    );
    assert_eq!(
        app.world.resource::<RecordedSignals>().seen,
        [
            ApplicationSignal::FocusGained,
            ApplicationSignal::FocusLost,
            ApplicationSignal::Suspended,
        ]
    );
    app.world.swap_events();
    let suspends = app.world.read_events::<ApplicationSuspendEvent>().unwrap().to_vec();
    assert_eq!(suspends, [ApplicationSuspendEvent { suspended: true }]);
    let focuses = app.world.read_events::<ApplicationFocusEvent>().unwrap().to_vec();
    assert_eq!(focuses, [ApplicationFocusEvent { focused: false }]);
    assert!(!app.world.resource::<WindowState>().resized);

    // Because suspend was delivered before resume, resuming later emits Resumed.
    report_application_lifecycle(&mut app.world, |lifecycle| lifecycle.set_suspended(false));
    app.update();
    app.world.swap_events();
    let suspends = app.world.read_events::<ApplicationSuspendEvent>().unwrap().to_vec();
    assert_eq!(suspends, [ApplicationSuspendEvent { suspended: false }]);
    assert_eq!(
        app.world.resource::<RecordedSignals>().seen.last(),
        Some(&ApplicationSignal::Resumed)
    );

    // Case 2: an open suspended window keeps its render demand on SurfaceWork.
    let mut work = SurfaceWork::default();
    work.suspended = true;
    let mut surfaces = BTreeMap::from([(PRIMARY_WINDOW_ID, work)]);
    demand.request_frame();
    report_application_lifecycle(&mut app.world, ApplicationLifecycle::warn_low_memory);
    run_unrendered_lifecycle_step(&mut app, false, &mut surfaces);

    assert_eq!(render_runs.load(Ordering::Relaxed), 2);
    assert!(
        surfaces[&PRIMARY_WINDOW_ID].requested,
        "pending global render demand transfers to open windows"
    );
    assert_eq!(
        app.world.resource::<RecordedSignals>().seen.last(),
        Some(&ApplicationSignal::LowMemory)
    );
    app.world.swap_events();
    let warnings = app.world.read_events::<ApplicationLowMemoryEvent>().unwrap().to_vec();
    assert_eq!(warnings.len(), 1);
}

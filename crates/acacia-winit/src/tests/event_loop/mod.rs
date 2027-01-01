use acacia_core::Vector2;
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};

use acacia_app::{
    App, AppExit, ApplicationFocus, ApplicationLifecycle, ApplicationSignal, ApplicationSignalCursor, FrameDemand,
    FrameExecution, FrameWork, PlayerSettings, PresentMode, WebRenderScaleMode,
};
use acacia_ecs::World;
use acacia_input_core::control_path::{ControlPathInterner, InputDeviceId};
use acacia_input_core::cursor::CursorState;
use acacia_input_core::provider::{InputDeviceDescription, InputProvider, PendingInputProviders};
use acacia_input_core::raw::TextInputEvent;
use acacia_input_core::raw::touch::MAX_FINGERS;
use acacia_input_core::types::InputValue;
use acacia_window::{PRIMARY_WINDOW_ID, WindowCommands, WindowDescriptor, WindowState, WindowTheme, Windows};
use winit::dpi::PhysicalSize;
use winit::window::Theme;

use super::app_state::{report_application_lifecycle, sync_application_focus};
use super::frame_timing::{canvas_scale_factor_from_extents, physical_canvas_size, web_render_scale_from_values};
#[cfg(not(target_arch = "wasm32"))]
use super::frame_timing::{idle_control_flow, native_frame_due, native_frame_interval, vsynced};
use super::input::{
    TouchKind, WinitInputQueue, allocate_touch_slot, emit_touch_control_events, touch_pointer_id, touch_window_events,
};
use super::runner::{finish_event_loop_run, prepare_app};
use super::windows::{from_winit_theme, winit_theme};
use super::{
    AppOwner, WinitError, WinitInputProvider, drain_window_commands_into_scratch, execution_for_work,
    requested_exit_code,
};

mod display;
mod frame_timing;
mod monitor;
mod monitors;
mod pointer_conventions;
mod system_preferences;
pub(super) mod warnings;
mod wheel_and_leave;
mod window_size;

#[test]
fn frame_work_maps_to_independent_schedule_execution() {
    assert_eq!(
        execution_for_work(FrameWork {
            update: true,
            render: true,
            timed: false,
        }),
        Some(FrameExecution::UpdateAndRender)
    );
    assert_eq!(
        execution_for_work(FrameWork {
            update: true,
            render: false,
            timed: false,
        }),
        Some(FrameExecution::UpdateOnly)
    );
    assert_eq!(
        execution_for_work(FrameWork {
            update: false,
            render: true,
            timed: false,
        }),
        Some(FrameExecution::RenderOnly)
    );
    assert_eq!(
        execution_for_work(FrameWork {
            update: false,
            render: false,
            timed: false,
        }),
        None
    );
}

#[test]
fn window_theme_maps_to_and_from_winit_theme() {
    assert_eq!(winit_theme(WindowTheme::System), None);
    assert_eq!(winit_theme(WindowTheme::Light), Some(Theme::Light));
    assert_eq!(winit_theme(WindowTheme::Dark), Some(Theme::Dark));
    assert_eq!(from_winit_theme(Theme::Light), WindowTheme::Light);
    assert_eq!(from_winit_theme(Theme::Dark), WindowTheme::Dark);
}

#[test]
fn winit_input_provider_drains_composition_events_separately() {
    let queue = Arc::new(std::sync::Mutex::new(WinitInputQueue::default()));
    queue
        .lock()
        .unwrap()
        .push_control(acacia_input_core::provider::QueuedInputEvent {
            device_id: InputDeviceId(0),
            control_path: std::borrow::Cow::Borrowed("Keyboard/KeyA"),
            value: acacia_input_core::types::InputValue::Button(true),
        });
    queue.lock().unwrap().push_text(TextInputEvent::Preedit {
        text: "ni".to_owned(),
        selection: Some((2, 2)),
    });
    let mut provider = WinitInputProvider::new(queue);
    let mut controls = Vec::new();
    let mut text_events = Vec::new();
    let mut interner = ControlPathInterner::new();
    let key_a = interner.intern("Keyboard/KeyA");

    provider.poll(&mut controls, &mut text_events, &mut interner);

    assert_eq!(controls.len(), 1);
    assert_eq!(controls[0].control, acacia_input_core::ControlId(key_a));
    assert_eq!(controls[0].value, acacia_input_core::types::InputValue::Button(true));
    assert_eq!(
        text_events,
        vec![TextInputEvent::Preedit {
            text: "ni".to_owned(),
            selection: Some((2, 2)),
        }]
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn route_menu_shortcuts_in_world_routes_focused_window_key_presses() {
    use acacia_window::{
        WindowEvent, WindowEventKind, WindowInputFrames, WindowMenu, WindowMenuEntry, WindowMenuItem, WindowMenus,
        WindowShortcut,
    };

    let mut world = World::new();
    let mut inputs = WindowInputFrames::default();
    inputs.ingest(&WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: WindowEventKind::Focused(true),
    });
    inputs.ingest(&WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: WindowEventKind::KeyboardInput {
            control_path: "Keyboard/F2".into(),
            pressed: true,
        },
    });
    world.insert_resource(inputs);

    let mut rename = WindowMenuItem::new("item.rename", "Rename", true);
    rename.shortcut = Some(WindowShortcut::new("Keyboard/F2", false, false));
    let mut menus = WindowMenus::default();
    menus.set(
        PRIMARY_WINDOW_ID,
        vec![WindowMenu::new("edit", "Edit", vec![WindowMenuEntry::Item(rename)])],
    );
    world.insert_resource(menus);

    super::menu::route_menu_shortcuts_in_world(&mut world);
    assert_eq!(
        world.resource_mut::<WindowMenus>().take_actions(PRIMARY_WINDOW_ID),
        vec!["item.rename"]
    );
}

#[test]
fn app_preparation_uses_the_authored_frame_policy() {
    let mut app = App::new();
    let demand = app.world.resource::<FrameDemand>().clone();
    let config = PlayerSettings {
        frame_update_mode: acacia_app::FrameUpdateMode::OnDemand,
        frame_render_mode: acacia_app::FrameRenderMode::OnDemand,
        ..PlayerSettings::default()
    };
    let apply = acacia_app::SettingsProvider::prepare_apply(config, &app.world).unwrap();
    apply(&mut app.world);

    let _ = prepare_app(&mut app);

    assert_eq!(demand.update_mode(), acacia_app::FrameUpdateMode::OnDemand);
    assert_eq!(demand.render_mode(), acacia_app::FrameRenderMode::OnDemand);
}

/// Focus a window that `Windows` already holds, the way `WindowEvent::Focused`
/// does, and re-derive the application-level aggregate from it.
fn set_window_focus(world: &mut World, id: acacia_core::WindowId, focused: bool) {
    world
        .resource_mut::<Windows>()
        .get_mut(id)
        .expect("window state")
        .focused = focused;
    sync_application_focus(world);
}

fn application_focused(world: &World) -> bool {
    world.resource::<ApplicationFocus>().focused()
}

/// A world holding two windows of one application, both unfocused, with the
/// application focus resource already derived from them. Windows are born
/// focused, so the fixture clears both the way the platform does when the app
/// starts in the background.
fn world_with_two_windows() -> (World, acacia_core::WindowId, acacia_core::WindowId) {
    let mut world = World::new();
    let mut windows = Windows::default();
    windows.insert(WindowState::from_descriptor_for(
        PRIMARY_WINDOW_ID,
        &WindowDescriptor::default(),
    ));
    let second = windows.create(&WindowDescriptor::default());
    for id in [PRIMARY_WINDOW_ID, second] {
        windows.get_mut(id).expect("window state").focused = false;
    }
    world.insert_resource(windows);
    sync_application_focus(&mut world);
    (world, PRIMARY_WINDOW_ID, second)
}

#[test]
fn application_focus_is_the_fold_over_every_window() {
    let (mut world, primary, second) = world_with_two_windows();
    assert!(!application_focused(&world));

    set_window_focus(&mut world, primary, true);
    assert!(application_focused(&world));

    set_window_focus(&mut world, second, true);
    set_window_focus(&mut world, primary, false);
    assert!(application_focused(&world));

    set_window_focus(&mut world, second, false);
    assert!(!application_focused(&world));
}

#[test]
fn moving_focus_between_two_windows_of_this_application_signals_nothing() {
    let (mut world, primary, second) = world_with_two_windows();
    let mut cursor = ApplicationSignalCursor::new();

    set_window_focus(&mut world, primary, true);
    assert_eq!(
        cursor.poll_world(&world),
        [None, Some(ApplicationSignal::FocusGained), None, None]
    );

    // Both halves of the move land in one frame, so the cursor samples the
    // aggregate only after it has settled back to focused.
    set_window_focus(&mut world, primary, false);
    set_window_focus(&mut world, second, true);
    assert_eq!(cursor.poll_world(&world), [None; 4]);

    set_window_focus(&mut world, second, false);
    assert_eq!(
        cursor.poll_world(&world),
        [None, Some(ApplicationSignal::FocusLost), None, None]
    );
}

#[test]
fn closing_the_last_focused_window_loses_application_focus() {
    let (mut world, _primary, second) = world_with_two_windows();
    let mut cursor = ApplicationSignalCursor::new();
    set_window_focus(&mut world, second, true);
    assert_eq!(
        cursor.poll_world(&world),
        [None, Some(ApplicationSignal::FocusGained), None, None]
    );

    world.resource_mut::<Windows>().remove(second);
    sync_application_focus(&mut world);

    assert!(!application_focused(&world));
    assert_eq!(
        cursor.poll_world(&world),
        [None, Some(ApplicationSignal::FocusLost), None, None]
    );
}

#[test]
fn a_lifecycle_report_records_the_change_and_asks_for_an_update() {
    let mut world = World::new();
    world.insert_resource(FrameDemand::default());
    let mut cursor = ApplicationSignalCursor::new();
    cursor.poll_world(&world);

    report_application_lifecycle(&mut world, |lifecycle| lifecycle.set_suspended(true));
    assert!(world.resource::<ApplicationLifecycle>().suspended());
    assert!(world.resource::<FrameDemand>().has_update_work());
    assert_eq!(
        cursor.poll_world(&world),
        [None, Some(ApplicationSignal::Suspended), None, None]
    );

    report_application_lifecycle(&mut world, ApplicationLifecycle::warn_low_memory);
    report_application_lifecycle(&mut world, |lifecycle| lifecycle.set_suspended(false));
    assert_eq!(
        cursor.poll_world(&world),
        [
            Some(ApplicationSignal::Resumed),
            None,
            Some(ApplicationSignal::LowMemory),
            None
        ]
    );
}

#[test]
fn requested_exit_code_observes_the_first_published_request() {
    let mut app = App::new();
    let exit = AppExit::default();
    app.add_resource(exit.clone());

    assert_eq!(requested_exit_code(&app), None);
    exit.request_with_code(23);
    exit.request_with_code(-17);

    assert_eq!(requested_exit_code(&app), Some(23));
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
#[test]
fn run_skips_the_event_loop_when_exit_was_already_requested() {
    let shutdowns = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let hook_shutdowns = shutdowns.clone();
    let mut app = App::new();
    let exit = AppExit::default();
    exit.request();
    app.add_resource(exit);
    app.add_shutdown_hook("count early exit shutdown", move |_| {
        hook_shutdowns.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    });

    assert!(crate::run_winit(app).is_ok());
    assert_eq!(shutdowns.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn app_owner_runs_shutdown_once_when_dropped() {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let hook_calls = calls.clone();
    let mut app = App::new();
    app.add_shutdown_hook("count shutdown", move |_| {
        hook_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    });

    drop(AppOwner::new(app));

    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn app_owner_runs_shutdown_during_unwind() {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let hook_calls = calls.clone();
    let mut app = App::new();
    app.add_shutdown_hook("count unwind shutdown", move |_| {
        hook_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    });

    let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _app = AppOwner::new(app);
        panic!("native event loop failed");
    }));

    assert!(unwind.is_err());
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn app_owner_drop_does_not_propagate_shutdown_hook_panic() {
    let mut app = App::new();
    app.add_shutdown_hook("panicking shutdown", |_| panic!("shutdown failed"));

    let drop_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        drop(AppOwner::new(app));
    }));

    assert!(drop_result.is_ok());
}

#[test]
fn app_owner_caches_and_observes_shutdown_failure() {
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let hook_calls = calls.clone();
    let mut app = App::new();
    app.add_shutdown_hook("failing shutdown", move |_| {
        hook_calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Err("shutdown failed".into())
    });
    let mut owner = AppOwner::new(app);

    owner.shutdown();
    owner.shutdown();
    let first = owner.observe_shutdown_failure().expect("shutdown should fail");
    let second = owner
        .observe_shutdown_failure()
        .expect("cached shutdown failure should remain observable");

    assert_eq!(first, second);
    assert_eq!(first.len(), 1);
    assert_eq!(first.failures()[0].name(), "failing shutdown");
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn event_loop_completion_returns_shutdown_failure() {
    let mut app = App::new();
    app.add_shutdown_hook("failing shutdown", |_| Err("shutdown failed".into()));
    let mut owner = AppOwner::new(app);

    let error = finish_event_loop_run(&mut owner, Ok(())).expect_err("shutdown should fail");

    let WinitError::Shutdown(failure) = error else {
        panic!("expected shutdown error");
    };
    assert_eq!(failure.failures()[0].name(), "failing shutdown");
}

#[test]
fn event_loop_failure_combines_with_shutdown_failure() {
    let mut app = App::new();
    app.add_shutdown_hook("failing shutdown", |_| Err("shutdown failed".into()));
    let mut owner = AppOwner::new(app);

    let error = finish_event_loop_run(&mut owner, Err(winit::error::EventLoopError::RecreationAttempt))
        .expect_err("both operations should fail");

    let WinitError::EventLoopAndShutdown { event_loop, shutdown } = error else {
        panic!("expected combined event-loop and shutdown error");
    };
    assert!(matches!(event_loop, winit::error::EventLoopError::RecreationAttempt));
    assert_eq!(shutdown.failures()[0].name(), "failing shutdown");
}

fn paths(events: &[(String, InputValue)]) -> Vec<&str> {
    events.iter().map(|(p, _)| p.as_str()).collect()
}

fn collect_touch_control_events(
    slot: usize,
    kind: TouchKind,
    position: [f32; 2],
    pressure: Option<f32>,
) -> Vec<(String, InputValue)> {
    let mut events = Vec::with_capacity(3);
    emit_touch_control_events(slot, kind, position, [0.0; 2], pressure, |path, value| {
        events.push((path.to_string(), value));
    });
    events
}

#[test]
fn touch_phase_codes_match_input_plugin_decoding() {
    // The input plugin decodes 1=Began, 2=Moved, 4=Ended, 5=Canceled.
    assert_eq!(TouchKind::Began.phase_code(), 1.0);
    assert_eq!(TouchKind::Moved.phase_code(), 2.0);
    assert_eq!(TouchKind::Ended.phase_code(), 4.0);
    assert_eq!(TouchKind::Canceled.phase_code(), 5.0);
}

#[test]
fn touch_kind_terminal_marks_ended_and_canceled_only() {
    assert!(!TouchKind::Began.is_terminal());
    assert!(!TouchKind::Moved.is_terminal());
    assert!(TouchKind::Ended.is_terminal());
    assert!(TouchKind::Canceled.is_terminal());
}

#[test]
fn began_reports_position_pressure_and_phase() {
    let events = collect_touch_control_events(0, TouchKind::Began, [12.0, 34.0], Some(0.5));
    assert_eq!(
        paths(&events),
        [
            "TouchScreen/Finger0/Position",
            "TouchScreen/Finger0/Pressure",
            "TouchScreen/Finger0/Phase",
        ]
    );
    assert_eq!(events[0].1, InputValue::Vector2(Vector2::new(12.0, 34.0)));
    assert!(matches!(events[1].1, InputValue::Axis(0.5)));
    assert!(matches!(events[2].1, InputValue::Axis(1.0)));
}

#[test]
fn moved_without_force_skips_pressure() {
    let events = collect_touch_control_events(3, TouchKind::Moved, [1.0, 2.0], None);
    assert_eq!(
        paths(&events),
        [
            "TouchScreen/Finger3/Position",
            "TouchScreen/Finger3/Delta",
            "TouchScreen/Finger3/Phase"
        ]
    );
    assert_eq!(events[1].1, InputValue::Vector2(Vector2::new(1.0, 2.0)));
    assert!(matches!(events[2].1, InputValue::Axis(2.0)));
}

#[test]
fn canceled_reports_phase_only() {
    // A canceled contact's location is meaningless, so only the phase is
    // reported; the engine retires the finger on the next frame.
    let events = collect_touch_control_events(1, TouchKind::Canceled, [9.0, 9.0], Some(1.0));
    assert_eq!(paths(&events), ["TouchScreen/Finger1/Phase"]);
    assert!(matches!(events[0].1, InputValue::Axis(5.0)));
}

#[test]
fn slot_assignment_is_stable_across_a_contact_lifetime() {
    let mut slots: [Option<u64>; MAX_FINGERS] = [None; MAX_FINGERS];
    // A new contact claims slot 0 and keeps it for moves/release lookups.
    assert_eq!(allocate_touch_slot(&mut slots, 7, true), Some(0));
    assert_eq!(allocate_touch_slot(&mut slots, 7, false), Some(0));
    // A second simultaneous contact takes the next free slot.
    assert_eq!(allocate_touch_slot(&mut slots, 9, true), Some(1));
    // Freeing slot 0 lets the lowest-index slot be reused by a later contact.
    slots[0] = None;
    assert_eq!(allocate_touch_slot(&mut slots, 42, true), Some(0));
}

#[test]
fn untracked_contact_without_allocation_is_dropped() {
    let mut slots: [Option<u64>; MAX_FINGERS] = [None; MAX_FINGERS];
    // A move/release for a contact we never saw begin must not allocate.
    assert_eq!(allocate_touch_slot(&mut slots, 5, false), None);
    assert!(slots.iter().all(Option::is_none));
}

#[test]
fn slot_table_exhaustion_drops_extra_contacts() {
    let mut slots: [Option<u64>; MAX_FINGERS] = [None; MAX_FINGERS];
    for id in 0..MAX_FINGERS as u64 {
        assert!(allocate_touch_slot(&mut slots, id, true).is_some());
    }
    // No free slot remains for an 11th simultaneous contact.
    assert_eq!(allocate_touch_slot(&mut slots, 999, true), None);
}

#[test]
fn window_command_drain_reuses_scratch_capacity() {
    let mut commands = WindowCommands::default();
    commands.set_title("first");
    commands.set_size(640, 360);

    let mut scratch = Vec::with_capacity(8);
    let initial_capacity = scratch.capacity();
    drain_window_commands_into_scratch(&mut commands, &mut scratch);

    assert_eq!(commands.queue.len(), 0);
    assert_eq!(scratch.len(), 2);
    assert!(scratch.capacity() >= initial_capacity);

    scratch.drain(..).for_each(drop);
    commands.set_present_mode(PresentMode::Off);
    drain_window_commands_into_scratch(&mut commands, &mut scratch);

    assert_eq!(commands.queue.len(), 0);
    assert_eq!(scratch.len(), 1);
    assert!(scratch.capacity() >= initial_capacity);
}

#[test]
fn web_canvas_backing_size_tracks_css_rect_and_render_scale() {
    let size = physical_canvas_size(591.0, 754.0, 2.0);
    assert_eq!(size, PhysicalSize::new(1182, 1508));
    assert_ne!(
        size,
        PhysicalSize::new(300, 150),
        "web redraw must not keep the browser canvas default backing size"
    );
}

#[test]
fn web_canvas_scale_factor_tracks_backing_to_css_rect() {
    assert_eq!(
        canvas_scale_factor_from_extents(Some(1280.0), Some(720.0), 2560, 1440),
        Some(2.0)
    );
}

#[test]
fn web_canvas_scale_factor_uses_available_axis() {
    assert_eq!(canvas_scale_factor_from_extents(Some(640.0), None, 960, 720), Some(1.5));
    assert_eq!(canvas_scale_factor_from_extents(None, Some(480.0), 960, 720), Some(1.5));
}

#[test]
fn web_render_scale_policy_uses_dpr_fixed_or_cap() {
    assert_eq!(
        web_render_scale_from_values(WebRenderScaleMode::DevicePixelRatio, 1.0, 1.5, 2.0),
        2.0
    );
    assert_eq!(
        web_render_scale_from_values(WebRenderScaleMode::Fixed, 1.25, 3.0, 2.0),
        1.25
    );
    assert_eq!(
        web_render_scale_from_values(WebRenderScaleMode::Capped, 1.0, 1.5, 2.0),
        1.5
    );
}

#[test]
fn adding_winit_provider_preserves_existing_gamepad_provider() {
    // Regression guard for the runner wiring: `prepare_app` must *add* the
    // winit provider, not replace the registry, or the gamepad provider that
    // `InputPlugin` registered (gilrs) is silently dropped.
    use acacia_input_core::InputProviderRegistry;
    use acacia_input_core::provider::MockProvider;

    let mut registry = InputProviderRegistry::new();
    let pad = InputDeviceDescription {
        id: InputDeviceId(50),
        layout: "Gamepad".into(),
        name: "Pad".to_string(),
        platform_user: None,
        controls: vec![],
    };
    registry.add(Box::new(MockProvider::with_devices(vec![pad])));

    let queue = Arc::new(std::sync::Mutex::new(WinitInputQueue::default()));
    registry.add(Box::new(WinitInputProvider::new(queue)));

    // `poll` refreshes the aggregated device list across providers.
    let mut events = Vec::new();
    let mut text_events = Vec::new();
    registry.poll(&mut events, &mut text_events, &mut ControlPathInterner::new());
    let layouts: Vec<&str> = registry.devices().iter().map(|d| d.layout.as_ref()).collect();
    assert!(layouts.contains(&"Gamepad"), "gamepad provider was dropped");
    assert!(layouts.contains(&"Keyboard"));
    assert!(layouts.contains(&"Mouse"));
}

#[test]
fn prepare_app_queues_input_only_for_a_registered_consumer() {
    let mut input_app = App::new();
    input_app.add_resource(PendingInputProviders::default());

    let (_, input_enabled) = prepare_app(&mut input_app);

    assert!(input_enabled);
    assert_eq!(input_app.world.resource::<PendingInputProviders>().0.len(), 1);
    assert!(input_app.world.get_resource::<CursorState>().is_some());

    let mut window_only_app = App::new();
    let (queue, input_enabled) = prepare_app(&mut window_only_app);

    assert!(!input_enabled);
    assert!(queue.lock().expect("input queue lock poisoned").is_empty());
    assert!(window_only_app.world.get_resource::<CursorState>().is_some());
}

#[test]
fn a_touch_contact_is_its_own_window_pointer() {
    // Slot 0 is contact one: the mouse keeps identity zero, so a finger never
    // arrives as the cursor.
    assert_eq!(touch_pointer_id(0), acacia_input_core::PointerId(1));
    assert_ne!(
        touch_pointer_id(0),
        acacia_input_core::PointerId::MOUSE,
        "a contact must never take the mouse identity"
    );

    let began = touch_window_events(1, TouchKind::Began, [12.0, 34.0], Some(0.5));
    assert_eq!(
        began,
        vec![
            acacia_window::WindowEventKind::PointerMoved {
                pointer: acacia_input_core::PointerId(2),
                kind: acacia_window::PointerKind::Touch,
                x: 12.0,
                y: 34.0,
                pressure: Some(0.5),
            },
            acacia_window::WindowEventKind::PointerButton {
                pointer: acacia_input_core::PointerId(2),
                kind: acacia_window::PointerKind::Touch,
                button: acacia_window::PointerButton::Left,
                pressed: true,
            },
        ]
    );

    // A move only relocates the contact; the press it already reported stands.
    assert_eq!(touch_window_events(1, TouchKind::Moved, [13.0, 35.0], None).len(), 1);

    // Ending reports the last position and releases; a cancel only cancels,
    // because a canceled contact's location says nothing and it never let go.
    let ended = touch_window_events(1, TouchKind::Ended, [13.0, 35.0], Some(0.25));
    assert_eq!(ended.len(), 2);
    let canceled = touch_window_events(1, TouchKind::Canceled, [13.0, 35.0], Some(0.25));
    assert_eq!(
        canceled,
        vec![acacia_window::WindowEventKind::PointerCancel {
            pointer: acacia_input_core::PointerId(2),
            kind: acacia_window::PointerKind::Touch,
        }]
    );
}

mod touch_delta;

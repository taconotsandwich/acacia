use acacia_ecs::World;

use super::super::{
    App, AppExit, ApplicationFocus, ApplicationLifecycle, ApplicationLowMemoryEvent, ApplicationSignal,
    ApplicationSignalCursor, ApplicationSuspendEvent,
};

fn focus(focused: bool) -> ApplicationFocus {
    let mut focus = ApplicationFocus::default();
    focus.set_focused(focused);
    focus
}

fn suspended(suspended: bool) -> ApplicationLifecycle {
    let mut lifecycle = ApplicationLifecycle::default();
    lifecycle.set_suspended(suspended);
    lifecycle
}

fn warned(times: u64) -> ApplicationLifecycle {
    let mut lifecycle = ApplicationLifecycle::default();
    for _ in 0..times {
        lifecycle.warn_low_memory();
    }
    lifecycle
}

fn running() -> ApplicationLifecycle {
    ApplicationLifecycle::default()
}

#[test]
fn focus_edges_are_reported_once_per_transition() {
    let mut cursor = ApplicationSignalCursor::new();

    assert_eq!(cursor.poll(focus(false), running(), false), [None; 4]);
    assert_eq!(
        cursor.poll(focus(true), running(), false),
        [None, Some(ApplicationSignal::FocusGained), None, None]
    );
    assert_eq!(cursor.poll(focus(true), running(), false), [None; 4]);
    assert_eq!(
        cursor.poll(focus(false), running(), false),
        [None, Some(ApplicationSignal::FocusLost), None, None]
    );
    assert_eq!(cursor.poll(focus(false), running(), false), [None; 4]);
}

#[test]
fn quit_is_reported_once_however_often_exit_is_requested() {
    let mut cursor = ApplicationSignalCursor::new();

    assert_eq!(
        cursor.poll(focus(false), running(), true),
        [None, None, None, Some(ApplicationSignal::Quit)]
    );
    assert_eq!(cursor.poll(focus(false), running(), true), [None; 4]);
    assert_eq!(cursor.poll(focus(false), running(), true), [None; 4]);
}

#[test]
fn a_focus_edge_is_delivered_before_the_quit_it_arrives_with() {
    let mut cursor = ApplicationSignalCursor::new();
    cursor.poll(focus(true), running(), false);

    assert_eq!(
        cursor.poll(focus(false), running(), true),
        [
            None,
            Some(ApplicationSignal::FocusLost),
            None,
            Some(ApplicationSignal::Quit)
        ]
    );
}

#[test]
fn suspension_edges_are_reported_once_per_transition() {
    let mut cursor = ApplicationSignalCursor::new();

    assert_eq!(
        cursor.poll(focus(false), suspended(true), false),
        [None, Some(ApplicationSignal::Suspended), None, None]
    );
    assert_eq!(cursor.poll(focus(false), suspended(true), false), [None; 4]);
    assert_eq!(
        cursor.poll(focus(false), suspended(false), false),
        [Some(ApplicationSignal::Resumed), None, None, None]
    );
    assert_eq!(cursor.poll(focus(false), suspended(false), false), [None; 4]);
}

#[test]
fn focus_is_lost_before_the_suspension_and_gained_after_the_resume() {
    let mut cursor = ApplicationSignalCursor::new();
    cursor.poll(focus(true), running(), false);

    assert_eq!(
        cursor.poll(focus(false), suspended(true), false),
        [
            Some(ApplicationSignal::FocusLost),
            Some(ApplicationSignal::Suspended),
            None,
            None
        ]
    );
    assert_eq!(
        cursor.poll(focus(true), suspended(false), false),
        [
            Some(ApplicationSignal::Resumed),
            Some(ApplicationSignal::FocusGained),
            None,
            None
        ]
    );
}

#[test]
fn a_suspension_that_ends_between_two_polls_is_not_an_event() {
    let mut cursor = ApplicationSignalCursor::new();
    let mut lifecycle = running();
    cursor.poll(focus(true), lifecycle, false);

    lifecycle.set_suspended(true);
    lifecycle.set_suspended(false);
    assert_eq!(cursor.poll(focus(true), lifecycle, false), [None; 4]);
}

#[test]
fn low_memory_is_one_signal_per_poll_that_saw_a_new_warning() {
    let mut cursor = ApplicationSignalCursor::new();
    cursor.poll(focus(false), running(), false);

    assert_eq!(
        cursor.poll(focus(false), warned(2), false),
        [None, None, Some(ApplicationSignal::LowMemory), None]
    );
    assert_eq!(cursor.poll(focus(false), warned(2), false), [None; 4]);
    assert_eq!(
        cursor.poll(focus(false), warned(3), true),
        [
            None,
            None,
            Some(ApplicationSignal::LowMemory),
            Some(ApplicationSignal::Quit)
        ]
    );
}

#[test]
fn a_warning_sent_before_the_first_poll_is_not_owed() {
    let mut cursor = ApplicationSignalCursor::new();

    assert_eq!(cursor.poll(focus(false), warned(1), false), [None; 4]);
    assert_eq!(
        cursor.poll(focus(false), warned(2), false),
        [None, None, Some(ApplicationSignal::LowMemory), None]
    );
}

#[test]
fn a_world_without_application_state_owes_nothing() {
    let world = World::new();
    let mut cursor = ApplicationSignalCursor::new();

    assert_eq!(cursor.poll_world(&world), [None; 4]);
}

#[test]
fn poll_world_reads_the_worlds_focus_lifecycle_and_exit_state() {
    let mut world = World::new();
    world.insert_resource(ApplicationFocus::default());
    world.insert_resource(ApplicationLifecycle::default());
    world.insert_resource(AppExit::default());
    let mut cursor = ApplicationSignalCursor::new();

    assert_eq!(cursor.poll_world(&world), [None; 4]);

    world.resource_mut::<ApplicationFocus>().set_focused(true);
    assert_eq!(
        cursor.poll_world(&world),
        [None, Some(ApplicationSignal::FocusGained), None, None]
    );

    world.resource_mut::<ApplicationLifecycle>().set_suspended(true);
    assert_eq!(
        cursor.poll_world(&world),
        [None, Some(ApplicationSignal::Suspended), None, None]
    );

    world.resource_mut::<ApplicationLifecycle>().warn_low_memory();
    assert_eq!(
        cursor.poll_world(&world),
        [None, None, Some(ApplicationSignal::LowMemory), None]
    );

    world.resource::<AppExit>().request();
    assert_eq!(
        cursor.poll_world(&world),
        [None, None, None, Some(ApplicationSignal::Quit)]
    );
    assert_eq!(cursor.poll_world(&world), [None; 4]);
}

#[test]
fn a_frame_publishes_suspension_and_low_memory_as_events() {
    let mut app = App::new();
    app.add_resource(ApplicationLifecycle::default());
    app.update();

    app.world.resource_mut::<ApplicationLifecycle>().set_suspended(true);
    app.world.resource_mut::<ApplicationLifecycle>().warn_low_memory();
    app.update();
    app.world.swap_events();

    let suspends: Vec<_> = app
        .world
        .read_events::<ApplicationSuspendEvent>()
        .map(|events| events.to_vec())
        .unwrap_or_default();
    assert_eq!(suspends, [ApplicationSuspendEvent { suspended: true }]);
    let warnings = app
        .world
        .read_events::<ApplicationLowMemoryEvent>()
        .map_or(0, |events| events.len());
    assert_eq!(warnings, 1);
}

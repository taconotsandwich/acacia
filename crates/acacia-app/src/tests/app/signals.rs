use acacia_ecs::World;

use super::super::{AppExit, ApplicationFocus, ApplicationSignal, ApplicationSignalCursor};

#[test]
fn focus_edges_are_reported_once_per_transition() {
    let mut cursor = ApplicationSignalCursor::new();

    assert_eq!(cursor.poll(false, false), [None, None]);
    assert_eq!(
        cursor.poll(true, false),
        [Some(ApplicationSignal::FocusGained), None]
    );
    assert_eq!(cursor.poll(true, false), [None, None]);
    assert_eq!(
        cursor.poll(false, false),
        [Some(ApplicationSignal::FocusLost), None]
    );
    assert_eq!(cursor.poll(false, false), [None, None]);
}

#[test]
fn quit_is_reported_once_however_often_exit_is_requested() {
    let mut cursor = ApplicationSignalCursor::new();

    assert_eq!(
        cursor.poll(false, true),
        [None, Some(ApplicationSignal::Quit)]
    );
    assert_eq!(cursor.poll(false, true), [None, None]);
    assert_eq!(cursor.poll(false, true), [None, None]);
}

#[test]
fn a_focus_edge_is_delivered_before_the_quit_it_arrives_with() {
    let mut cursor = ApplicationSignalCursor::new();
    cursor.poll(true, false);

    assert_eq!(
        cursor.poll(false, true),
        [
            Some(ApplicationSignal::FocusLost),
            Some(ApplicationSignal::Quit)
        ]
    );
}

#[test]
fn a_world_without_application_state_owes_nothing() {
    let world = World::new();
    let mut cursor = ApplicationSignalCursor::new();

    assert_eq!(cursor.poll_world(&world), [None, None]);
}

#[test]
fn poll_world_reads_the_worlds_focus_and_exit_state() {
    let mut world = World::new();
    world.insert_resource(ApplicationFocus::default());
    world.insert_resource(AppExit::default());
    let mut cursor = ApplicationSignalCursor::new();

    assert_eq!(cursor.poll_world(&world), [None, None]);

    world.resource_mut::<ApplicationFocus>().set_focused(true);
    assert_eq!(
        cursor.poll_world(&world),
        [Some(ApplicationSignal::FocusGained), None]
    );

    world.resource::<AppExit>().request();
    assert_eq!(
        cursor.poll_world(&world),
        [None, Some(ApplicationSignal::Quit)]
    );
    assert_eq!(cursor.poll_world(&world), [None, None]);
}

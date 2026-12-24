use super::*;

fn slowed(time: TimeSnapshot) -> TimeSnapshot {
    TimeSnapshot {
        scale: 0.5,
        paused: true,
        ..time
    }
}

#[test]
fn a_scope_gives_back_the_snapshot_its_operation_left() {
    let given = TimeSnapshot {
        frame_count: 7,
        ..Default::default()
    };
    let (read_back, left) = with_script_time_snapshot(given, || {
        assert!(set_script_time_snapshot(slowed(given)));
        script_time_snapshot()
    });
    assert_eq!(read_back, Some(slowed(given)), "the change reads back inside the scope");
    assert_eq!(left, slowed(given));
    assert_eq!(script_time_snapshot(), None, "no snapshot outlives its scope");
}

#[test]
fn a_scope_whose_operation_changes_nothing_gives_back_what_it_was_given() {
    let given = TimeSnapshot {
        frame_count: 3,
        ..Default::default()
    };
    let ((), left) = with_script_time_snapshot(given, || {});
    assert_eq!(left, given);
}

#[test]
fn a_set_outside_every_scope_leaves_no_snapshot() {
    assert!(!set_script_time_snapshot(slowed(TimeSnapshot::default())));
    assert_eq!(script_time_snapshot(), None);
}

#[test]
fn an_inner_scope_keeps_its_changes_from_the_outer_one() {
    let outer = TimeSnapshot::default();
    let ((), left) = with_script_time_snapshot(outer, || {
        let ((), inner_left) = with_script_time_snapshot(outer, || {
            set_script_time_snapshot(slowed(outer));
        });
        assert_eq!(inner_left, slowed(outer));
        assert_eq!(script_time_snapshot(), Some(outer));
    });
    assert_eq!(left, outer);
}

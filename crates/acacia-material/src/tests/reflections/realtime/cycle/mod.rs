use super::*;
fn key() -> CaptureKey {
    CaptureKey {
        position: Vec3::ZERO,
        culling_mask: u32::MAX,
    }
}
fn finish(cycle: &mut Cycle) {
    for face in 0..6 {
        assert_eq!(cycle.next_face(), Some(face));
        cycle.face_completed();
    }
    assert!(cycle.ready_to_filter());
    cycle.published();
}
#[test]
fn policies_and_coalesced_requests_preserve_complete_cycles() {
    let mut cycle = Cycle::default();
    assert!(!cycle.plan(key(), ReflectionProbeUpdate::OnDemand, false));
    assert!(cycle.plan(key(), ReflectionProbeUpdate::OnDemand, true));
    assert!(cycle.plan(key(), ReflectionProbeUpdate::OnDemand, true));
    assert!(cycle.plan(key(), ReflectionProbeUpdate::OnDemand, true));
    finish(&mut cycle);
    assert!(cycle.plan(key(), ReflectionProbeUpdate::OnDemand, false));
    finish(&mut cycle);
    assert!(!cycle.plan(key(), ReflectionProbeUpdate::OnDemand, false));
    assert!(!cycle.plan(key(), ReflectionProbeUpdate::OnLoad, false));
    assert!(cycle.plan(key(), ReflectionProbeUpdate::EveryFrame, false));
}
#[test]
fn sliced_faces_restart_after_position_or_mask_change_and_publish_only_at_six() {
    let mut cycle = Cycle::default();
    assert!(cycle.plan(key(), ReflectionProbeUpdate::OnLoad, false));
    cycle.face_completed();
    assert!(!cycle.ready_to_filter());
    assert!(cycle.plan(
        CaptureKey {
            position: Vec3::X,
            ..key()
        },
        ReflectionProbeUpdate::OnLoad,
        false
    ));
    assert_eq!(cycle.next_face(), Some(0));
    cycle.face_completed();
    assert!(cycle.plan(
        CaptureKey {
            position: Vec3::X,
            culling_mask: 1
        },
        ReflectionProbeUpdate::OnLoad,
        false
    ));
    finish(&mut cycle);
    assert!(!cycle.plan(key(), ReflectionProbeUpdate::OnLoad, false));
}

#[test]
fn planning_failed_attempts_keeps_pending_faces_and_on_demand_work() {
    let mut cycle = Cycle::default();
    assert!(cycle.plan(key(), ReflectionProbeUpdate::OnDemand, true));
    assert_eq!(cycle.planned_faces(1).collect::<Vec<_>>(), [0]);
    assert_eq!(
        cycle.planned_faces(6).collect::<Vec<_>>(),
        [0, 1, 2, 3, 4, 5]
    );
    assert_eq!(cycle.next_face(), Some(0));
    assert!(!cycle.ready_to_filter());
    // An admitted attempt that fails before rendering completes no face.
    assert!(cycle.plan(key(), ReflectionProbeUpdate::OnDemand, false));
    assert_eq!(cycle.planned_faces(1).collect::<Vec<_>>(), [0]);
    cycle.face_completed();
    assert_eq!(cycle.planned_faces(6).collect::<Vec<_>>(), [1, 2, 3, 4, 5]);
    assert_eq!(cycle.next_face(), Some(1));
    assert!(!cycle.ready_to_filter());
    assert!(cycle.plan(key(), ReflectionProbeUpdate::OnDemand, true));
    for _ in 1..6 {
        cycle.face_completed();
    }
    cycle.published();
    assert!(cycle.plan(key(), ReflectionProbeUpdate::OnDemand, false));
    assert_eq!(cycle.next_face(), Some(0));
}

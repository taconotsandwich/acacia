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

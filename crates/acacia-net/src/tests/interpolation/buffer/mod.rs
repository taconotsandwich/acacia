use super::*;
use glam::{Quat, Vec3};
use std::f32::consts::PI;

fn ent(i: u32) -> Entity {
    Entity::new(i, 1)
}

fn params(render_tick: u32, cap: u32) -> SamplingParams {
    SamplingParams {
        render_tick,
        extrapolation_cap: cap,
    }
}

#[test]
fn push_then_newest_returns_pushed_value() {
    let mut b = SnapshotBuffer::<f32>::new();
    b.push(ent(0), 10, 3.5);
    let n = b.newest(ent(0)).unwrap();
    assert_eq!(n.tick, 10);
    assert_eq!(n.value, 3.5);
    assert!(b.oldest(ent(0)).is_none());
}

#[test]
fn push_two_then_sample_midpoint_f32() {
    let mut b = SnapshotBuffer::<f32>::new();
    b.push(ent(0), 10, 0.0);
    b.push(ent(0), 20, 10.0);
    let v = b.sample(ent(0), params(15, 6)).unwrap();
    assert!((v - 5.0).abs() < 1e-5);
}

#[test]
fn push_two_then_sample_midpoint_vec3() {
    let mut b = SnapshotBuffer::<Vec3>::new();
    b.push(ent(0), 10, Vec3::ZERO);
    b.push(ent(0), 20, Vec3::new(10.0, 0.0, 0.0));
    let v = b.sample(ent(0), params(15, 6)).unwrap();
    assert!((v - Vec3::new(5.0, 0.0, 0.0)).length() < 1e-5);
}

#[test]
fn slerp_midpoint_quat() {
    // 180° endpoints; slerp direction is ambiguous (see the test
    // of the same shape in `interpolate.rs`). Either +PI/2 or
    // -PI/2 is a valid midpoint.
    let mut b = SnapshotBuffer::<Quat>::new();
    b.push(ent(0), 10, Quat::from_rotation_y(0.0));
    b.push(ent(0), 20, Quat::from_rotation_y(PI));
    let v = b.sample(ent(0), params(15, 6)).unwrap();
    let plus = Quat::from_rotation_y(PI / 2.0);
    let minus = Quat::from_rotation_y(-PI / 2.0);
    let d_plus = v.dot(plus).abs();
    let d_minus = v.dot(minus).abs();
    assert!(
        d_plus > 0.999 || d_minus > 0.999,
        "v={v:?}, neither +PI/2 nor -PI/2; |dot| = ({d_plus}, {d_minus})"
    );
}

#[test]
fn slerp_quarter_arc_quat() {
    // Non-antipodal: short-arc midpoint is well-defined.
    let mut b = SnapshotBuffer::<Quat>::new();
    b.push(ent(0), 10, Quat::from_rotation_y(0.0));
    b.push(ent(0), 20, Quat::from_rotation_y(PI / 2.0));
    let v = b.sample(ent(0), params(15, 6)).unwrap();
    let expected = Quat::from_rotation_y(PI / 4.0);
    let dot = v.dot(expected).abs();
    assert!(dot > 0.999, "dot={dot}, v={v:?}, expected={expected:?}");
}

#[test]
fn out_of_order_push_is_ignored() {
    let mut b = SnapshotBuffer::<f32>::new();
    b.push(ent(0), 20, 10.0);
    b.push(ent(0), 15, 99.0); // older than newest -> stale, ignored
    let n = b.newest(ent(0)).unwrap();
    assert_eq!(n.tick, 20);
    assert_eq!(n.value, 10.0);
    // No older entry because the second push was ignored.
    assert!(b.oldest(ent(0)).is_none());
}

#[test]
fn equal_tick_push_overwrites() {
    let mut b = SnapshotBuffer::<f32>::new();
    b.push(ent(0), 20, 10.0);
    b.push(ent(0), 20, 11.0); // same tick -> overwrite
    let n = b.newest(ent(0)).unwrap();
    assert_eq!(n.value, 11.0);
}

#[test]
fn three_pushes_keeps_only_last_two() {
    let mut b = SnapshotBuffer::<f32>::new();
    b.push(ent(0), 10, 0.0);
    b.push(ent(0), 20, 5.0);
    b.push(ent(0), 30, 10.0);
    let o = b.oldest(ent(0)).unwrap();
    let n = b.newest(ent(0)).unwrap();
    assert_eq!(o.tick, 20);
    assert_eq!(o.value, 5.0);
    assert_eq!(n.tick, 30);
    assert_eq!(n.value, 10.0);
}

#[test]
fn sample_before_oldest_clamps_to_oldest() {
    let mut b = SnapshotBuffer::<f32>::new();
    b.push(ent(0), 10, 0.0);
    b.push(ent(0), 20, 10.0);
    let v = b.sample(ent(0), params(5, 6)).unwrap();
    assert_eq!(v, 0.0);
}

#[test]
fn extrapolation_within_cap_projects() {
    let mut b = SnapshotBuffer::<f32>::new();
    b.push(ent(0), 10, 0.0);
    b.push(ent(0), 20, 10.0);
    // Render at tick 25 (5 past newer, within cap=6): t = 5/10 -> 15.
    let v = b.sample(ent(0), params(25, 6)).unwrap();
    assert!((v - 15.0).abs() < 1e-5);
}

#[test]
fn extrapolation_past_cap_freezes() {
    let mut b = SnapshotBuffer::<f32>::new();
    b.push(ent(0), 10, 0.0);
    b.push(ent(0), 20, 10.0);
    // Cap = 6, overshoot = 7 -> freeze at newer value (10.0).
    let v = b.sample(ent(0), params(27, 6)).unwrap();
    assert_eq!(v, 10.0);
}

#[test]
fn single_snapshot_returns_value_as_is() {
    let mut b = SnapshotBuffer::<f32>::new();
    b.push(ent(0), 10, 3.5);
    // No older entry; sample yields the single value regardless of tick.
    assert_eq!(b.sample(ent(0), params(1, 6)).unwrap(), 3.5);
    assert_eq!(b.sample(ent(0), params(99, 6)).unwrap(), 3.5);
}

#[test]
fn sample_returns_none_for_unknown_entity() {
    let b = SnapshotBuffer::<f32>::new();
    assert!(b.sample(ent(0), params(1, 6)).is_none());
}

#[test]
fn remove_drops_entity() {
    let mut b = SnapshotBuffer::<f32>::new();
    b.push(ent(0), 10, 0.0);
    b.remove(ent(0));
    assert!(b.is_empty());
    assert!(b.newest(ent(0)).is_none());
}

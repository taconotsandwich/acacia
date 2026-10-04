use super::*;

#[test]
fn lerp_test_midpoint() {
    let mut buf = SnapshotBuffer::<ScalarValue>::new();
    let e = Entity::new(0, 1);
    buf.push(e, 10, ScalarValue { x: 0.0 });
    buf.push(e, 20, ScalarValue { x: 10.0 });
    let v = buf
        .sample(
            e,
            SamplingParams {
                render_tick: 15,
                extrapolation_cap: 6,
            },
        )
        .expect("sample at tick=15");
    assert!(
        (v.x - 5.0).abs() < 1e-5,
        "expected ScalarValue::x ≈ 5.0, got {}",
        v.x
    );
}

// ---------------------------------------------------------------------------
// 2. Slerp test
// ---------------------------------------------------------------------------

#[test]
fn slerp_test_midpoint() {
    let mut buf = SnapshotBuffer::<Rot>::new();
    let e = Entity::new(0, 1);
    buf.push(e, 10, Rot::from_quat(Quat::from_rotation_y(0.0)));
    buf.push(e, 20, Rot::from_quat(Quat::from_rotation_y(PI)));
    let v = buf
        .sample(
            e,
            SamplingParams {
                render_tick: 15,
                extrapolation_cap: 6,
            },
        )
        .expect("sample at tick=15");
    let q = v.quat();
    let plus = Quat::from_rotation_y(PI / 2.0);
    let minus = Quat::from_rotation_y(-PI / 2.0);
    let d_plus = q.dot(plus).abs();
    let d_minus = q.dot(minus).abs();
    assert!(
        d_plus > 0.999 || d_minus > 0.999,
        "midpoint q={q:?} not approximately ±PI/2 (|dot| = ({d_plus}, {d_minus}))"
    );
}

// ---------------------------------------------------------------------------
// 3. Extrapolation cap with a single snapshot
// ---------------------------------------------------------------------------

#[test]
fn extrapolation_cap_single_snapshot_freezes() {
    let mut buf = SnapshotBuffer::<ScalarValue>::new();
    let e = Entity::new(0, 1);
    let single = ScalarValue { x: 7.0 };
    buf.push(e, 10, single);

    // With only one snapshot, there is no velocity to extrapolate;
    // the buffer returns the single value regardless of render_tick.
    // Mimic the spec test: advance render tick by `delay + cap + 1`.
    let delay = 1u32;
    let cap = 6u32;
    let render_tick = 10 + delay + cap + 1; // 18

    let v = buf
        .sample(
            e,
            SamplingParams {
                render_tick,
                extrapolation_cap: cap,
            },
        )
        .expect("sample with single snapshot");
    assert_eq!(v, single, "single-snapshot sample must freeze on its value");
}

// ---------------------------------------------------------------------------
// 4. Out-of-order ticks
// ---------------------------------------------------------------------------

#[test]
fn out_of_order_ticks_stale_dropped() {
    let mut buf = SnapshotBuffer::<ScalarValue>::new();
    let e = Entity::new(0, 1);
    // Newer arrives first, then stale.
    buf.push(e, 20, ScalarValue { x: 20.0 });
    buf.push(e, 15, ScalarValue { x: 99.0 }); // stale - ignored
    let newer = buf.newest(e).unwrap();
    assert_eq!(newer.tick, 20);
    assert_eq!(newer.value.x, 20.0);
    // The stale push must not become `older` either: with no older
    // entry, sampling beyond the single snapshot freezes on it.
    assert!(buf.oldest(e).is_none());

    // Pushing a fresh-but-equal tick overwrites the newer slot but
    // does not promote stale into older.
    buf.push(e, 20, ScalarValue { x: 21.0 });
    assert_eq!(buf.newest(e).unwrap().value.x, 21.0);
    assert!(buf.oldest(e).is_none());

    // Now a strictly newer push promotes the previous newer to older.
    buf.push(e, 25, ScalarValue { x: 30.0 });
    assert_eq!(buf.oldest(e).unwrap().tick, 20);
    assert_eq!(buf.oldest(e).unwrap().value.x, 21.0);
    assert_eq!(buf.newest(e).unwrap().value.x, 30.0);
}

// ---------------------------------------------------------------------------
// 5. End-to-end: live loopback, server mutates Position, client
//    interpolation produces smooth values over 3 ticks.
// ---------------------------------------------------------------------------

use super::*;
use crate::curve::CurveKey;
use glam::{Vec2, Vec3};

/// A zero-everything context for the given delta time.
fn ctx_dt(delta_time: f32) -> ModifierContext<Vec3> {
    ModifierContext {
        delta_time,
        elapsed: 0.0,
        emitter_position: Vec3::ZERO,
        emitter_velocity: Vec3::ZERO,
    }
}

#[test]
fn gravity_integrates_velocity_and_position() {
    // Semi-implicit (symplectic) Euler: update velocity first, then move by
    // the *new* velocity. Over N steps the velocity is exact for constant
    // acceleration, but position picks up a known bias: the closed form
    // sums to g*dt^2 * N(N+1)/2, whereas the analytic free-fall is
    // 0.5*g*(N*dt)^2 = g*dt^2 * N^2/2. The difference is
    // 0.5*g*dt^2*N = 0.5*g*dt*t, i.e. the integrator *overshoots* in the
    // direction of g (here, slightly more negative than analytic).
    let dt = 1.0 / 60.0;
    let steps = 120; // 2 simulated seconds.
    let g = -9.81_f32;

    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::ZERO, Vec3::ZERO, 1000.0);
    let modifier = Modifier::Gravity {
        acceleration: Vec3::new(0.0, g, 0.0),
    };
    let ctx = ctx_dt(dt);

    for _ in 0..steps {
        modifier.apply(&mut buf, &ctx);
        // Integrate position with the freshly-updated velocity.
        let v = buf.velocities()[0];
        buf.positions_mut()[0] = buf.positions()[0] + v * dt;
    }

    let t = steps as f32 * dt;
    let vy = buf.velocities()[0].y;
    // Velocity is exact for constant acceleration under Euler.
    assert!(
        (vy - g * t).abs() < 1e-3,
        "vy = {vy}, expected ~= {}",
        g * t
    );

    // Position sits between analytic and (analytic - bias) since the
    // overshoot is in the direction of g (negative). `bias` is the known
    // magnitude 0.5*|g|*dt*t (~0.16 m here, under 1% of the ~19.6 m drop).
    // Allow a tiny float epsilon on each side.
    let analytic = 0.5 * g * t * t;
    let bias = 0.5 * (-g) * dt * t;
    let py = buf.positions()[0].y;
    assert!(
        py <= analytic + 1e-2 && py >= analytic - bias - 1e-2,
        "py = {py}, analytic = {analytic}, bias = {bias}"
    );
}

#[test]
fn linear_drag_scales_speed_exactly() {
    let dt = 0.1_f32;
    let k = 2.0_f32;
    let v_in = Vec3::new(3.0, 4.0, 0.0); // length 5.
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::ZERO, v_in, 1.0);

    let modifier = Modifier::LinearDrag { drag: k };
    modifier.apply(&mut buf, &ctx_dt(dt));

    let factor = 1.0 - k * dt; // 0.8.
    let expected_len = v_in.length() * factor;
    let out_len = buf.velocities()[0].length();
    assert!(
        (out_len - expected_len).abs() < 1e-5,
        "out_len = {out_len}, expected = {expected_len}"
    );
}

#[test]
fn linear_drag_clamps_to_zero_no_negative() {
    // drag*dt = 3.0 > 1, so the factor must clamp to 0 (not go negative).
    let dt = 1.0_f32;
    let k = 3.0_f32;
    let mut buf = ParticleBuffer::<Vec2>::with_capacity(1);
    buf.push(Vec2::ZERO, Vec2::new(10.0, -7.0), 1.0);

    let ctx = ModifierContext::<Vec2> {
        delta_time: dt,
        elapsed: 0.0,
        emitter_position: Vec2::ZERO,
        emitter_velocity: Vec2::ZERO,
    };
    Modifier::LinearDrag { drag: k }.apply(&mut buf, &ctx);

    let out = buf.velocities()[0];
    assert_eq!(out, Vec2::ZERO, "over-damped drag must clamp to zero");
}

#[test]
fn color_over_lifetime_enables_and_samples() {
    // 2-key gradient red -> blue; particle at the midpoint of its life.
    let red = Vec4::new(1.0, 0.0, 0.0, 1.0);
    let blue = Vec4::new(0.0, 0.0, 1.0, 1.0);
    let gradient = Gradient::from_keys(vec![CurveKey::new(0.0, red), CurveKey::new(1.0, blue)]);

    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::ZERO, Vec3::ZERO, 2.0);
    buf.ages_mut()[0] = 1.0; // t = 0.5.

    assert!(buf.colors().is_none(), "color disabled before apply");
    Modifier::ColorOverLifetime {
        gradient: gradient.clone(),
    }
    .apply(&mut buf, &ctx_dt(0.0));

    let colors = buf.colors().expect("color enabled after apply");
    let expected = gradient.sample(0.5);
    assert!(
        colors[0].abs_diff_eq(expected, 1e-6),
        "color = {:?}, expected = {:?}",
        colors[0],
        expected
    );
    assert!(colors[0].abs_diff_eq(Vec4::new(0.5, 0.0, 0.5, 1.0), 1e-6));
}

#[test]
fn size_over_lifetime_enables_and_samples() {
    let curve = Curve::from_keys(vec![CurveKey::new(0.0, 1.0_f32), CurveKey::new(1.0, 5.0)]);

    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::ZERO, Vec3::ZERO, 4.0);
    buf.ages_mut()[0] = 2.0; // t = 0.5.

    assert!(buf.sizes().is_none(), "size disabled before apply");
    Modifier::SizeOverLifetime {
        curve: curve.clone(),
    }
    .apply(&mut buf, &ctx_dt(0.0));

    let sizes = buf.sizes().expect("size enabled after apply");
    let expected = curve.sample(0.5); // 3.0.
    assert!(
        (sizes[0] - expected).abs() < 1e-6,
        "size = {}, expected = {expected}",
        sizes[0]
    );
    assert!((sizes[0] - 3.0).abs() < 1e-6);
}

#[test]
fn noise_velocity_is_finite_3d() {
    let modifier = Modifier::Noise {
        frequency: 1.5,
        amplitude: 4.0,
        octaves: 3,
        scroll_speed: 0.7,
    };

    // Several distinct positions / elapsed values act as "seeds".
    let positions = [
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(12.3, -4.5, 7.8),
        Vec3::new(-100.0, 200.0, -300.0),
        Vec3::new(0.001, 0.002, 0.003),
        Vec3::new(1e6, -1e6, 5e5),
    ];
    for (i, &p) in positions.iter().enumerate() {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
        buf.push(p, Vec3::ZERO, 1.0);
        let ctx = ModifierContext::<Vec3> {
            delta_time: 1.0 / 60.0,
            elapsed: i as f32 * 1.37,
            emitter_position: Vec3::ZERO,
            emitter_velocity: Vec3::ZERO,
        };
        modifier.apply(&mut buf, &ctx);
        let v = buf.velocities()[0];
        assert!(
            v.is_finite(),
            "noise produced non-finite velocity {v:?} at {p:?}"
        );
    }
}

#[test]
fn noise_velocity_is_finite_2d() {
    let modifier = Modifier::Noise {
        frequency: 0.5,
        amplitude: 2.0,
        octaves: 4,
        scroll_speed: 1.0,
    };
    let positions = [
        Vec2::new(0.0, 0.0),
        Vec2::new(3.3, -9.9),
        Vec2::new(-500.0, 500.0),
        Vec2::new(1e7, -1e7),
    ];
    for (i, &p) in positions.iter().enumerate() {
        let mut buf = ParticleBuffer::<Vec2>::with_capacity(1);
        buf.push(p, Vec2::ZERO, 1.0);
        let ctx = ModifierContext::<Vec2> {
            delta_time: 0.016,
            elapsed: i as f32 * 2.5,
            emitter_position: Vec2::ZERO,
            emitter_velocity: Vec2::ZERO,
        };
        modifier.apply(&mut buf, &ctx);
        let v = buf.velocities()[0];
        assert!(
            v.is_finite(),
            "2D noise produced non-finite velocity {v:?} at {p:?}"
        );
    }
}

#[test]
fn noise_is_deterministic() {
    let modifier = Modifier::Noise {
        frequency: 1.0,
        amplitude: 3.0,
        octaves: 2,
        scroll_speed: 0.5,
    };
    let make = || {
        let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
        buf.push(Vec3::new(1.0, 2.0, 3.0), Vec3::ZERO, 1.0);
        let ctx = ModifierContext::<Vec3> {
            delta_time: 0.02,
            elapsed: 4.2,
            emitter_position: Vec3::ZERO,
            emitter_velocity: Vec3::ZERO,
        };
        modifier.apply(&mut buf, &ctx);
        buf.velocities()[0]
    };
    assert_eq!(make(), make(), "noise must be deterministic");
}

#[test]
fn velocity_over_lifetime_adds_offset() {
    let curve = Curve::from_keys(vec![
        CurveKey::new(0.0, Vec3::ZERO),
        CurveKey::new(1.0, Vec3::new(0.0, 10.0, 0.0)),
    ]);
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), 2.0);
    buf.ages_mut()[0] = 1.0; // t = 0.5 -> offset (0, 5, 0).

    Modifier::VelocityOverLifetime { curve }.apply(&mut buf, &ctx_dt(0.016));
    let v = buf.velocities()[0];
    assert!(v.abs_diff_eq(Vec3::new(1.0, 5.0, 0.0), 1e-5), "v = {v:?}");
}

#[test]
fn force_over_lifetime_scales_by_dt() {
    let dt = 0.5_f32;
    let curve = Curve::constant(Vec3::new(0.0, 8.0, 0.0));
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
    buf.ages_mut()[0] = 0.5;

    Modifier::ForceOverLifetime { curve }.apply(&mut buf, &ctx_dt(dt));
    // vel += 8 * dt = 4 in y.
    let v = buf.velocities()[0];
    assert!(v.abs_diff_eq(Vec3::new(0.0, 4.0, 0.0), 1e-5), "v = {v:?}");
}

#[test]
fn limit_velocity_hard_clamp() {
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::ZERO, Vec3::new(0.0, 0.0, 20.0), 1.0); // speed 20.
    Modifier::LimitVelocity {
        max_speed: 5.0,
        damping: 1.0,
    }
    .apply(&mut buf, &ctx_dt(0.016));
    let v = buf.velocities()[0];
    assert!((v.length() - 5.0).abs() < 1e-5, "len = {}", v.length());
    // Direction preserved.
    assert!(v.normalize_or_zero().abs_diff_eq(Vec3::Z, 1e-5));
}

#[test]
fn limit_velocity_below_max_unchanged() {
    let v_in = Vec3::new(1.0, 2.0, 2.0); // length 3.
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::ZERO, v_in, 1.0);
    Modifier::LimitVelocity {
        max_speed: 10.0,
        damping: 1.0,
    }
    .apply(&mut buf, &ctx_dt(0.016));
    assert_eq!(
        buf.velocities()[0],
        v_in,
        "speed below max must be untouched"
    );
}

#[test]
fn limit_velocity_partial_damping() {
    // speed 10, max 4, damping 0.5 -> target = 10 + (4-10)*0.5 = 7.
    let mut buf = ParticleBuffer::<Vec2>::with_capacity(1);
    buf.push(Vec2::ZERO, Vec2::new(10.0, 0.0), 1.0);
    let ctx = ModifierContext::<Vec2> {
        delta_time: 0.016,
        elapsed: 0.0,
        emitter_position: Vec2::ZERO,
        emitter_velocity: Vec2::ZERO,
    };
    Modifier::LimitVelocity {
        max_speed: 4.0,
        damping: 0.5,
    }
    .apply(&mut buf, &ctx);
    assert!((buf.velocities()[0].length() - 7.0).abs() < 1e-5);
}

#[test]
fn inherit_velocity_current_adds_each_frame() {
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
    let ctx = ModifierContext::<Vec3> {
        delta_time: 0.016,
        elapsed: 0.0,
        emitter_position: Vec3::ZERO,
        emitter_velocity: Vec3::new(0.0, 0.0, 10.0),
    };
    let m = Modifier::InheritVelocity {
        factor: 0.5,
        mode: InheritMode::Current,
    };
    m.apply(&mut buf, &ctx);
    assert!(buf.velocities()[0].abs_diff_eq(Vec3::new(0.0, 0.0, 5.0), 1e-5));
    // Applies again next frame (cumulative).
    m.apply(&mut buf, &ctx);
    assert!(buf.velocities()[0].abs_diff_eq(Vec3::new(0.0, 0.0, 10.0), 1e-5));
}

#[test]
fn inherit_velocity_initial_is_noop_in_apply() {
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0), 1.0);
    let ctx = ModifierContext::<Vec3> {
        delta_time: 0.016,
        elapsed: 0.0,
        emitter_position: Vec3::ZERO,
        emitter_velocity: Vec3::new(100.0, 100.0, 100.0),
    };
    Modifier::InheritVelocity {
        factor: 1.0,
        mode: InheritMode::Initial,
    }
    .apply(&mut buf, &ctx);
    // No change: Initial inheritance happens at spawn, not in apply.
    assert_eq!(buf.velocities()[0], Vec3::new(1.0, 1.0, 1.0));
}

#[test]
fn rotation_over_lifetime_sets_angle() {
    let curve = Curve::from_keys(vec![
        CurveKey::new(0.0, 0.0_f32),
        CurveKey::new(1.0, std::f32::consts::PI),
    ]);
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::ZERO, Vec3::ZERO, 2.0);
    buf.ages_mut()[0] = 1.0; // t = 0.5 -> PI/2.
    Modifier::RotationOverLifetime { curve }.apply(&mut buf, &ctx_dt(0.016));
    let rot = buf.rotations().expect("rotation enabled")[0];
    assert!(
        (rot - std::f32::consts::FRAC_PI_2).abs() < 1e-5,
        "rot = {rot}"
    );
}

#[test]
fn texture_sheet_writes_frame_to_custom_slot_zero() {
    // 4x4 grid = 16 frames, single linear cycle, particle near end of life.
    let curve = Curve::from_keys(vec![CurveKey::new(0.0, 0.0_f32), CurveKey::new(1.0, 1.0)]);
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
    buf.ages_mut()[0] = 0.5; // t = 0.5 -> progress 0.5 -> frame 8.
    Modifier::TextureSheetAnimation {
        grid: UVec2::new(4, 4),
        frame_curve: curve,
        cycles: 1,
    }
    .apply(&mut buf, &ctx_dt(0.016));
    let data = buf.custom_data().expect("custom_data enabled");
    assert_eq!(data[0][0], 8.0, "frame index in slot 0");
    // Untouched reserved slots stay zero.
    assert_eq!([data[0][1], data[0][2], data[0][3]], [0.0, 0.0, 0.0]);
}

#[test]
fn texture_sheet_reaches_final_frame_at_end_of_life() {
    // 4x4 grid = 16 frames, single cycle. At end-of-life (t = 1.0) the
    // animation must reach the LAST cell (frame 15), not wrap back to 0.
    // Pre-fix, `(1.0 * 1).fract() == 0.0` mapped the end of life to frame 0.
    let curve = Curve::from_keys(vec![CurveKey::new(0.0, 0.0_f32), CurveKey::new(1.0, 1.0)]);
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
    buf.ages_mut()[0] = 1.0; // t = 1.0 -> end of life.
    Modifier::TextureSheetAnimation {
        grid: UVec2::new(4, 4),
        frame_curve: curve,
        cycles: 1,
    }
    .apply(&mut buf, &ctx_dt(0.016));
    let data = buf.custom_data().expect("custom_data enabled");
    assert_eq!(data[0][0], 15.0, "end of life shows the final frame, not 0");
}

#[test]
fn texture_sheet_interior_cycle_boundary_still_wraps() {
    // With cycles = 2, the midpoint of life (t = 0.5) sits exactly on the
    // boundary between the two cycles: raw = 0.5 * 2 = 1.0, which is < the
    // cycle count (2), so it wraps back to frame 0 rather than snapping to
    // the last frame. Only the true end of life (raw >= cycles) snaps.
    let curve = Curve::from_keys(vec![CurveKey::new(0.0, 0.0_f32), CurveKey::new(1.0, 1.0)]);
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
    buf.ages_mut()[0] = 0.5; // t = 0.5 -> interior cycle boundary.
    Modifier::TextureSheetAnimation {
        grid: UVec2::new(4, 4),
        frame_curve: curve,
        cycles: 2,
    }
    .apply(&mut buf, &ctx_dt(0.016));
    let data = buf.custom_data().expect("custom_data enabled");
    assert_eq!(data[0][0], 0.0, "interior cycle boundary wraps to frame 0");
}

#[test]
fn texture_sheet_huge_grid_does_not_overflow() {
    // A hostile/huge grid (65536 * 65536 overflows u32) must not panic; the
    // saturating multiply yields a sane, in-range frame index.
    let curve = Curve::from_keys(vec![CurveKey::new(0.0, 0.0_f32), CurveKey::new(1.0, 1.0)]);
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::ZERO, Vec3::ZERO, 1.0);
    buf.ages_mut()[0] = 0.5;
    Modifier::TextureSheetAnimation {
        grid: UVec2::new(65536, 65536),
        frame_curve: curve,
        cycles: 1,
    }
    .apply(&mut buf, &ctx_dt(0.016));
    let data = buf.custom_data().expect("custom_data enabled");
    let frame = data[0][0];
    // frame_count saturates to u32::MAX; the frame index stays < that.
    assert!(frame.is_finite());
    assert!(
        frame >= 0.0 && frame < u32::MAX as f32,
        "frame {frame} is in range"
    );
}

#[test]
fn sub_emitter_trigger_is_noop() {
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0), 1.0);
    Modifier::SubEmitterTrigger {
        event: SubEmitterEvent::Death,
    }
    .apply(&mut buf, &ctx_dt(0.016));
    // Buffer is entirely unchanged.
    assert_eq!(buf.positions()[0], Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(buf.velocities()[0], Vec3::new(4.0, 5.0, 6.0));
    assert!(buf.colors().is_none());
    assert!(buf.custom_data().is_none());
}

#[test]
fn zero_lifetime_is_skipped_no_nan() {
    // A particle with lifetime 0 must be skipped by lifetime-driven
    // modifiers (no division by zero / NaN).
    let curve = Curve::from_keys(vec![CurveKey::new(0.0, 1.0_f32), CurveKey::new(1.0, 9.0)]);
    let mut buf = ParticleBuffer::<Vec3>::with_capacity(1);
    buf.push(Vec3::ZERO, Vec3::ZERO, 0.0); // lifetime 0.
    Modifier::SizeOverLifetime { curve }.apply(&mut buf, &ctx_dt(0.016));
    // Size was enabled but left at its default (1.0), not NaN.
    let s = buf.sizes().expect("size enabled")[0];
    assert!(s.is_finite());
    assert_eq!(s, 1.0);
}

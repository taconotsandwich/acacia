use super::*;

#[test]
fn an_authored_angle_turns_a_3d_particle_about_y_and_a_2d_one_by_itself() {
    assert_eq!(<Vec3 as SimVec>::rotation_from_angle(0.5), Quat::from_rotation_y(0.5));
    assert_eq!(<Vec3 as SimVec>::spin_from_rate(2.0), Vec3::new(0.0, 2.0, 0.0));
    assert_eq!(<Vec2 as SimVec>::rotation_from_angle(0.5), 0.5);
    assert_eq!(<Vec2 as SimVec>::spin_from_rate(2.0), 2.0);
}

#[test]
fn a_3d_spin_turns_the_start_in_its_own_frame() {
    let start = Quat::from_rotation_x(0.4);
    let spin = Vec3::new(0.0, 0.0, 1.5);
    let spun = <Vec3 as SimVec>::spun(start, spin, 2.0);
    assert!(spun.abs_diff_eq(start * Quat::from_rotation_z(3.0), 1e-6));
    assert_eq!(<Vec3 as SimVec>::spun(start, Vec3::ZERO, 2.0), start);
    assert_eq!(<Vec2 as SimVec>::spun(0.25, 1.5, 2.0), 3.25);
}

#[test]
fn a_turn_adds_about_the_facing_axis() {
    let rotation = Quat::from_rotation_x(0.4);
    assert!(<Vec3 as SimVec>::turned(rotation, 0.7).abs_diff_eq(rotation * Quat::from_rotation_y(0.7), 1e-6));
    assert_eq!(<Vec2 as SimVec>::turned(0.25, 0.5), 0.75);
}

#[test]
fn untrusted_rotations_and_spins_become_finite() {
    let scaled = Quat::from_xyzw(0.0, 3.0, 0.0, 4.0);
    assert!(<Vec3 as SimVec>::finite_rotation(scaled).abs_diff_eq(Quat::from_xyzw(0.0, 0.6, 0.0, 0.8), 1e-6));
    assert_eq!(
        <Vec3 as SimVec>::finite_rotation(Quat::from_xyzw(0.0, 0.0, 0.0, 0.0)),
        Quat::IDENTITY
    );
    assert_eq!(
        <Vec3 as SimVec>::finite_rotation(Quat::from_xyzw(f32::NAN, 0.0, 0.0, 1.0)),
        Quat::IDENTITY
    );
    assert_eq!(
        <Vec3 as SimVec>::finite_rotation(Quat::from_xyzw(f32::MAX, f32::MAX, 0.0, 0.0)),
        Quat::IDENTITY
    );
    assert_eq!(
        <Vec3 as SimVec>::finite_spin(Vec3::new(f32::NAN, 2.0, f32::NEG_INFINITY)),
        Vec3::new(0.0, 2.0, 0.0)
    );
    assert_eq!(<Vec2 as SimVec>::finite_rotation(f32::INFINITY), 0.0);
    assert_eq!(<Vec2 as SimVec>::finite_rotation(1.5), 1.5);
    assert_eq!(<Vec2 as SimVec>::finite_spin(f32::NAN), 0.0);
    assert_eq!(<Vec2 as SimVec>::finite_spin(-1.5), -1.5);
}

#[test]
fn rotations_and_spins_round_trip_through_their_gpu_lanes() {
    let rotation = Quat::from_rotation_x(0.4);
    assert_eq!(<Vec3 as ParticleVec>::rotation_lanes(rotation), rotation.to_array());
    assert_eq!(
        <Vec3 as ParticleVec>::rotation_from_lanes(rotation.to_array()),
        rotation
    );
    assert_eq!(
        <Vec3 as ParticleVec>::spin_lanes(Vec3::new(1.0, 2.0, 3.0)),
        [1.0, 2.0, 3.0]
    );
    assert_eq!(
        <Vec3 as ParticleVec>::spin_from_lanes([1.0, 2.0, 3.0]),
        Vec3::new(1.0, 2.0, 3.0)
    );
    assert_eq!(<Vec2 as ParticleVec>::rotation_lanes(0.5), [0.5, 0.0, 0.0, 0.0]);
    assert_eq!(<Vec2 as ParticleVec>::rotation_from_lanes([0.5, 9.0, 9.0, 9.0]), 0.5);
    assert_eq!(<Vec2 as ParticleVec>::spin_lanes(-2.0), [-2.0, 0.0, 0.0]);
    assert_eq!(<Vec2 as ParticleVec>::spin_from_lanes([-2.0, 9.0, 9.0]), -2.0);
}

use super::*;

/// A display matrix as a container stores it: nine little-endian 32-bit
/// entries, the four that matter in 16.16.
fn matrix(a: f32, b: f32, c: f32, d: f32) -> Vec<u8> {
    let fixed = |value: f32| ((value * 65_536.0).round() as i32).to_le_bytes();
    let mut bytes = Vec::with_capacity(36);
    for entry in [
        fixed(a),
        fixed(b),
        [0; 4],
        fixed(c),
        fixed(d),
        [0; 4],
        [0; 4],
        [0; 4],
        1_073_741_824i32.to_le_bytes(),
    ] {
        bytes.extend_from_slice(&entry);
    }
    bytes
}

fn read(bytes: &[u8]) -> Option<(Rotation, bool)> {
    display_matrix(bytes).and_then(rotation_and_mirror)
}

/// The four matrices a container actually writes. y grows downward, so the
/// coded x axis landing at (0, 1) is a quarter turn clockwise.
#[test]
fn the_quarter_turns_a_container_writes_are_read_back_as_themselves() {
    for (a, b, c, d, rotation) in [
        (1.0, 0.0, 0.0, 1.0, Rotation::None),
        (0.0, 1.0, -1.0, 0.0, Rotation::Cw90),
        (-1.0, 0.0, 0.0, -1.0, Rotation::Cw180),
        (0.0, -1.0, 1.0, 0.0, Rotation::Cw270),
    ] {
        assert_eq!(
            read(&matrix(a, b, c, d)),
            Some((rotation, false)),
            "{a} {b} {c} {d}"
        );
    }
}

/// A front camera writes a reflection, which is a mirror and a turn rather
/// than either alone. Factoring the mirror out first is what makes the
/// remaining angle a rotation at all.
#[test]
fn a_reflection_is_read_as_a_mirror_and_a_turn() {
    assert_eq!(
        read(&matrix(-1.0, 0.0, 0.0, 1.0)),
        Some((Rotation::None, true))
    );
    assert_eq!(
        read(&matrix(1.0, 0.0, 0.0, -1.0)),
        Some((Rotation::Cw180, true))
    );
    // Both axes land on each other, which is a mirror and three quarter turns
    // rather than a mirror and one: taking the mirror out first leaves the
    // coded x axis pointing up, not down.
    assert_eq!(
        read(&matrix(0.0, 1.0, 1.0, 0.0)),
        Some((Rotation::Cw270, true))
    );
}

/// The scale a matrix carries is a display size, which the pixel aspect ratio
/// answers for. A uniformly scaled turn is still that turn.
#[test]
fn a_scaled_matrix_names_the_same_turn() {
    assert_eq!(
        read(&matrix(0.0, 2.0, -2.0, 0.0)),
        Some((Rotation::Cw90, false))
    );
    assert_eq!(
        read(&matrix(0.5, 0.0, 0.0, 0.5)),
        Some((Rotation::None, false))
    );
}

/// Anything the engine cannot express is refused rather than approximated: a
/// 30-degree rotation shown upright is wrong, and shown at 0 or 90 is a
/// picture nobody authored.
#[test]
fn an_angle_that_is_not_a_quarter_turn_is_refused() {
    let radians = 30f32.to_radians();
    assert_eq!(
        read(&matrix(
            radians.cos(),
            radians.sin(),
            -radians.sin(),
            radians.cos()
        )),
        None
    );
    // A degenerate matrix names no orientation at all.
    assert_eq!(read(&matrix(0.0, 0.0, 0.0, 0.0)), None);
    // And side data too short to hold nine entries is not a display matrix.
    assert_eq!(read(&[0; 20]), None);
}

/// The engine's own composition has to agree with what the matrix meant, or
/// the two halves are each self-consistently wrong. A quarter turn clockwise
/// puts the coded bottom-left corner at the displayed top-left.
#[test]
fn the_turn_read_here_composes_the_way_the_container_meant_it() {
    let (rotation, mirrored) = read(&matrix(0.0, 1.0, -1.0, 0.0)).expect("a quarter turn");
    let geometry = DisplayGeometry {
        rotation,
        mirrored,
        ..Default::default()
    };
    let m = geometry.sample_transform([64.0, 64.0]);
    let at = |x: f32, y: f32| [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]];
    assert_eq!(at(0.0, 0.0), [0.0, 1.0]);
    assert_eq!(at(1.0, 0.0), [0.0, 0.0]);
    assert_eq!(geometry.display_size([1920.0, 1080.0]), [1080.0, 1920.0]);
}

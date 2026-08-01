use glam::Quat;

/// Spherical linear interpolation choosing the shortest arc.
///
/// Standard `Quat::slerp` may take the long path when the quaternions are in
/// opposite hemispheres. This helper negates `b` when the dot product is
/// negative, ensuring the shortest rotation is interpolated.
pub fn slerp_shortest(a: Quat, b: Quat, t: f32) -> Quat {
    let dot = a.dot(b);
    let b = if dot < 0.0 { -b } else { b };
    a.slerp(b, t)
}

//! Shared contact payload types across 2D and 3D physics events.

/// Single contact point recorded during a physics collision.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ContactPoint<V> {
    pub position: V,
    pub normal: V,
    pub penetration: f32,
    pub normal_impulse: f32,
}

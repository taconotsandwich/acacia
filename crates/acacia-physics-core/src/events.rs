//! Shared contact payload types across 2D and 3D physics events.

/// Single contact point recorded during a physics collision.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ContactPoint<V> {
    pub position: V,
    /// Unit length, from the first entity of the event to the second.
    pub normal: V,
    pub penetration: f32,
    pub normal_impulse: f32,
}

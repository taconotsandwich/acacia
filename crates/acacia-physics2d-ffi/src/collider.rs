//! `Collider2D` exports: its properties and its shape.
//!
//! Every write reads and validates against the collider the script sees and
//! goes through [`checked_write`](acacia_scripting_core::checked_write), so a
//! deferred write lands in the script overlay at once and in the world when
//! the dispatch ends. A write to an entity without a `Collider2D` fails with
//! `ComponentNotFound`: scripts do not add colliders.

mod props;
mod shape;

pub use props::{acacia_collider2d_get_props, acacia_collider2d_set_props};
pub(crate) use shape::ShapeArgs;
pub use shape::{acacia_collider2d_get_shape, acacia_collider2d_get_shape_points, acacia_collider2d_set_shape};

pub(crate) const COLLIDER_OVERLAY_KEY: &str = "acacia.collider2d.component";
pub(crate) const MISSING_COLLIDER: &str = "entity has no Collider2D";

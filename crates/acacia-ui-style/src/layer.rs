//! Cascade layer identifiers and declarations (CSS Cascade 5 § 6.4).

use serde::{Deserialize, Serialize};

use crate::media::MediaCondition;

/// One segment of a cascade layer name path.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LayerSegment {
    /// An authored layer name segment, such as `base` in `@layer base.reset`.
    Named(String),
    /// A unique anonymous layer within its owning stylesheet.
    Anonymous(u32),
}

/// A cascade layer declaration in authored source order.
///
/// Both `@layer a, b;` statements and `@layer a { ... }` blocks record their
/// layer path the first time it appears so the cascade establishes layer order
/// from first declaration rather than from the order rules appear.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerDeclaration {
    /// Full path of the declared layer, outermost segment first.
    pub path: Vec<LayerSegment>,
    /// Optional `@media` condition enclosing the declaration.
    pub condition: Option<MediaCondition>,
}

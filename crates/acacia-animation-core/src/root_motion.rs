use serde::{Deserialize, Serialize};

/// How root motion is applied to the entity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum RootMotionMode {
    /// Root motion is discarded.
    #[default]
    None,
    /// Root motion is applied directly to the entity's transform.
    Transform,
    /// Root motion is converted to rigidbody velocity via the physics system.
    Physics,
    /// Root motion is exposed to scripts; game code handles it.
    Script,
}

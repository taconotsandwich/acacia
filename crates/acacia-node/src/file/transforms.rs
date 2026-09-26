/// Transform data as stored in TOML.
#[cfg(feature = "dimension-3d")]
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[cfg_attr(
    any(feature = "authoring", all(test, feature = "std")),
    derive(Serialize)
)]
#[serde(deny_unknown_fields)]
pub struct TransformData3D {
    #[serde(
        default,
        rename = "__acacia",
        skip_serializing_if = "ComponentMetadata::is_default"
    )]
    pub metadata: ComponentMetadata,
    #[serde(default = "default_position")]
    pub position: [f32; 3],
    #[serde(default = "default_rotation")]
    pub rotation: [f32; 4],
    #[serde(default = "default_scale")]
    pub scale: [f32; 3],
}

#[cfg(feature = "dimension-3d")]
impl Default for TransformData3D {
    fn default() -> Self {
        Self {
            metadata: ComponentMetadata::default(),
            position: default_position(),
            rotation: default_rotation(),
            scale: default_scale(),
        }
    }
}

#[cfg(feature = "dimension-3d")]
fn default_position() -> [f32; 3] {
    [0.0, 0.0, 0.0]
}
#[cfg(feature = "dimension-3d")]
fn default_rotation() -> [f32; 4] {
    [0.0, 0.0, 0.0, 1.0]
} // identity quaternion (x,y,z,w)
#[cfg(feature = "dimension-3d")]
fn default_scale() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

/// 2D transform data as stored in TOML. `[node.transform_2d]` table.
#[cfg(feature = "dimension-2d")]
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[cfg_attr(
    any(feature = "authoring", all(test, feature = "std")),
    derive(Serialize)
)]
#[serde(deny_unknown_fields)]
pub struct TransformData2D {
    #[serde(
        default,
        rename = "__acacia",
        skip_serializing_if = "ComponentMetadata::is_default"
    )]
    pub metadata: ComponentMetadata,
    #[serde(default = "default_position_2d")]
    pub position: [f32; 2],
    /// Rotation in radians (on the wire; Rust uses radians, C# wrappers convert to degrees).
    #[serde(default)]
    pub rotation: f32,
    #[serde(default = "default_scale_2d")]
    pub scale: [f32; 2],
}

#[cfg(feature = "dimension-2d")]
impl Default for TransformData2D {
    fn default() -> Self {
        Self {
            metadata: ComponentMetadata::default(),
            position: default_position_2d(),
            rotation: 0.0,
            scale: default_scale_2d(),
        }
    }
}

#[cfg(feature = "dimension-2d")]
fn default_position_2d() -> [f32; 2] {
    [0.0, 0.0]
}
#[cfg(feature = "dimension-2d")]
fn default_scale_2d() -> [f32; 2] {
    [1.0, 1.0]
}


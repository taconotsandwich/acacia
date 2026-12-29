#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use serde::Deserialize;
#[cfg(all(
    any(feature = "dimension-2d", feature = "dimension-3d"),
    any(feature = "authoring", all(test, feature = "std"))
))]
use serde::Serialize;

#[cfg(all(feature = "dimension-2d", any(feature = "authoring", all(test, feature = "std"))))]
fn serialize_f32_decimal<S: serde::Serializer>(value: &f32, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_f64(acacia_binary::f32_to_decimal_f64(*value))
}

#[cfg(all(
    any(feature = "dimension-2d", feature = "dimension-3d"),
    any(feature = "authoring", all(test, feature = "std"))
))]
fn serialize_f32_array<S: serde::Serializer, const N: usize>(
    values: &[f32; N],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeSeq;
    let mut seq = serializer.serialize_seq(Some(N))?;
    for value in values {
        seq.serialize_element(&acacia_binary::f32_to_decimal_f64(*value))?;
    }
    seq.end()
}

/// Transform data as stored in TOML.
#[cfg(feature = "dimension-3d")]
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[cfg_attr(any(feature = "authoring", all(test, feature = "std")), derive(Serialize))]
#[serde(deny_unknown_fields)]
pub struct TransformData3D {
    #[serde(default = "default_position")]
    #[cfg_attr(
        any(feature = "authoring", all(test, feature = "std")),
        serde(serialize_with = "serialize_f32_array")
    )]
    pub position: [f32; 3],
    #[serde(default = "default_rotation")]
    #[cfg_attr(
        any(feature = "authoring", all(test, feature = "std")),
        serde(serialize_with = "serialize_f32_array")
    )]
    pub rotation: [f32; 4],
    #[serde(default = "default_scale")]
    #[cfg_attr(
        any(feature = "authoring", all(test, feature = "std")),
        serde(serialize_with = "serialize_f32_array")
    )]
    pub scale: [f32; 3],
}

#[cfg(feature = "dimension-3d")]
impl Default for TransformData3D {
    fn default() -> Self {
        Self {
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
#[cfg_attr(any(feature = "authoring", all(test, feature = "std")), derive(Serialize))]
#[serde(deny_unknown_fields)]
pub struct TransformData2D {
    #[serde(default = "default_position_2d")]
    #[cfg_attr(
        any(feature = "authoring", all(test, feature = "std")),
        serde(serialize_with = "serialize_f32_array")
    )]
    pub position: [f32; 2],
    /// Rotation in radians (on the wire; Rust uses radians, C# wrappers convert to degrees).
    #[serde(default)]
    #[cfg_attr(
        any(feature = "authoring", all(test, feature = "std")),
        serde(serialize_with = "serialize_f32_decimal")
    )]
    pub rotation: f32,
    #[serde(default = "default_scale_2d")]
    #[cfg_attr(
        any(feature = "authoring", all(test, feature = "std")),
        serde(serialize_with = "serialize_f32_array")
    )]
    pub scale: [f32; 2],
}

#[cfg(feature = "dimension-2d")]
impl Default for TransformData2D {
    fn default() -> Self {
        Self {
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

use acacia_core::{Asset, Resource};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// A mip-major Rgba16Float cube. Each mip stores +X, -X, +Y, -Y, +Z, -Z.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "ReflectionProbeDataFields")]
pub struct ReflectionProbeData {
    face_size: u32,
    mip_count: u32,
    rgba16_float: Vec<u16>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ReflectionProbeDataFields {
    face_size: u32,
    mip_count: u32,
    rgba16_float: Vec<u16>,
}

impl TryFrom<ReflectionProbeDataFields> for ReflectionProbeData {
    type Error = &'static str;

    fn try_from(value: ReflectionProbeDataFields) -> Result<Self, Self::Error> {
        Self::new(value.face_size, value.mip_count, value.rgba16_float)
    }
}

impl Resource for ReflectionProbeData {}
impl Asset for ReflectionProbeData {
    const TYPE_NAME: &'static str = "acacia.light3d.reflectionprobedata";
}

impl ReflectionProbeData {
    pub fn new(face_size: u32, mip_count: u32, rgba16_float: Vec<u16>) -> Result<Self, &'static str> {
        if channel_count(face_size, mip_count) != Some(rgba16_float.len()) {
            return Err("invalid reflection cube dimensions, mip count or texel length");
        }
        Ok(Self {
            face_size,
            mip_count,
            rgba16_float,
        })
    }

    pub fn face_size(&self) -> u32 {
        self.face_size
    }
    pub fn mip_count(&self) -> u32 {
        self.mip_count
    }
    pub fn rgba16_float(&self) -> &[u16] {
        &self.rgba16_float
    }

    pub fn baked_path(scene: &Path, node: Uuid) -> PathBuf {
        scene.with_extension(format!("lighting-reflection-{node}.acaciadata"))
    }

    #[cfg(any(feature = "authoring", test))]
    pub fn to_source(&self) -> Result<String, toml::ser::Error> {
        crate::data_source::to_source(self)
    }

    #[cfg(any(feature = "authoring", test))]
    pub fn from_source(source: &str) -> Result<Self, crate::data_source::LightingDataSourceError> {
        crate::data_source::from_source(source)
    }

    #[cfg(any(feature = "authoring", test))]
    pub fn encode(&self) -> Result<Vec<u8>, acacia_binary::BinaryError> {
        acacia_binary::typed_payload::encode(Self::TYPE_NAME, self)
    }

    #[doc(hidden)]
    pub fn decode(bytes: &[u8]) -> Result<Self, acacia_binary::BinaryError> {
        acacia_binary::typed_payload::decode(Self::TYPE_NAME, bytes)
    }
}

fn channel_count(face_size: u32, mip_count: u32) -> Option<usize> {
    if !face_size.is_power_of_two() || mip_count == 0 || mip_count > face_size.ilog2() + 1 {
        return None;
    }
    let mut total = 0usize;
    for mip in 0..mip_count {
        let edge = (face_size >> mip) as usize;
        total = total.checked_add(edge.checked_mul(edge)?.checked_mul(24)?)?;
    }
    (total.checked_mul(2)?.checked_add(16)? <= i32::MAX as usize).then_some(total)
}

pub(crate) struct ReflectionProbeDataLoader;
impl AssetLoader for ReflectionProbeDataLoader {
    type Asset = ReflectionProbeData;
    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        ReflectionProbeData::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))
    }
    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

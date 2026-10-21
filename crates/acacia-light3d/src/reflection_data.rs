use acacia_core::{Asset, Resource};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// A mip-major Rgba16Float cube. Each mip stores +X, -X, +Y, -Y, +Z, -Z.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReflectionProbeData {
    face_size: u32,
    mip_count: u32,
    rgba16_float: Vec<u16>,
}

impl Resource for ReflectionProbeData {}
impl Asset for ReflectionProbeData {
    const TYPE_NAME: &'static str = "acacia.light3d.reflectionprobedata";
}

impl ReflectionProbeData {
    pub fn new(
        face_size: u32,
        mip_count: u32,
        rgba16_float: Vec<u16>,
    ) -> Result<Self, &'static str> {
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
        scene
            .with_extension("lighting.acaciadata")
            .join("reflections")
            .join(format!("{node}.cube"))
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(16 + self.rgba16_float.len() * 2);
        bytes.extend_from_slice(b"ACUB");
        for value in [1, self.face_size, self.mip_count] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        for value in &self.rgba16_float {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() < 16 || &bytes[..8] != b"ACUB\x01\0\0\0" {
            return Err("invalid reflection cube header");
        }
        let face_size = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
        let mip_count = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
        let count =
            channel_count(face_size, mip_count).ok_or("invalid reflection cube dimensions")?;
        if bytes.len() != 16 + count * 2 {
            return Err("reflection cube texel length does not match its mip chain");
        }
        Self::new(
            face_size,
            mip_count,
            bytes[16..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|value| u16::from_le_bytes([value[0], value[1]]))
                .collect(),
        )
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
        ReflectionProbeData::decode(bytes).map_err(|error| AssetError::Deserialize(error.into()))
    }
    fn extensions(&self) -> &[&str] {
        &["cube"]
    }
}

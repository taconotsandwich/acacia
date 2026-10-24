use std::path::{Path, PathBuf};

use acacia_core::{Asset, Resource};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use glam::Vec3;
use half::f16;
use uuid::Uuid;

use crate::ProbeVolumeSample;

pub const MAX_LIGHTMAP_SIZE: u32 = 2048;
pub const LIGHTMAP_COEFFICIENT_LAYERS: usize = 4;
const HEADER: usize = 16;

/// Indirect diffuse irradiance/pi in four RGBA16Float layers: L0, L1x,
/// L1y, L1z, evaluated with world-space normals. L0 alpha is coverage;
/// filtered coefficients must be divided by filtered coverage before use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LightmapData {
    size: [u32; 2],
    rgba16_float: Vec<u16>,
}

impl Resource for LightmapData {}
impl Asset for LightmapData {
    const TYPE_NAME: &'static str = "acacia.light3d.lightmapdata";
}

impl LightmapData {
    pub fn new(size: [u32; 2], rgba16_float: Vec<u16>) -> Result<Self, &'static str> {
        if channels(size) != Some(rgba16_float.len()) {
            return Err("invalid lightmap dimensions or texel length");
        }
        Ok(Self { size, rgba16_float })
    }

    pub fn from_samples(
        size: [u32; 2],
        samples: &[ProbeVolumeSample],
    ) -> Result<Self, &'static str> {
        let count = channels(size).ok_or("invalid lightmap dimensions")?;
        let texels = count / (LIGHTMAP_COEFFICIENT_LAYERS * 4);
        if samples.len() != texels {
            return Err("lightmap sample count does not match dimensions");
        }
        let mut packed = vec![0; count];
        for (index, sample) in samples.iter().enumerate() {
            let coverage = if sample.validity.is_finite() {
                sample.validity.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let values = [
                (sample.l0 * coverage).extend(coverage),
                (sample.l1[0] * coverage).extend(0.0),
                (sample.l1[1] * coverage).extend(0.0),
                (sample.l1[2] * coverage).extend(0.0),
            ];
            for (layer, value) in values.into_iter().enumerate() {
                for (channel, value) in value.to_array().into_iter().enumerate() {
                    packed[(layer * texels + index) * 4 + channel] =
                        crate::probe_volume_data::encode_channel(value);
                }
            }
        }
        Self::new(size, packed)
    }

    pub fn size(&self) -> [u32; 2] {
        self.size
    }
    pub fn rgba16_float(&self) -> &[u16] {
        &self.rgba16_float
    }

    pub fn sample(&self, index: usize) -> Option<ProbeVolumeSample> {
        let texels = (self.size[0] * self.size[1]) as usize;
        if index >= texels {
            return None;
        }
        let layer = |layer| {
            let at = (layer * texels + index) * 4;
            let rgb = Vec3::from_array(
                [0, 1, 2].map(|c| f32::from(f16::from_bits(self.rgba16_float[at + c]))),
            );
            (rgb, f32::from(f16::from_bits(self.rgba16_float[at + 3])))
        };
        Some(ProbeVolumeSample {
            l0: layer(0).0,
            l1: [layer(1).0, layer(2).0, layer(3).0],
            validity: layer(0).1,
            sky_visibility: [0.0; 4],
        })
    }

    pub fn baked_path(scene: &Path, node: Uuid) -> PathBuf {
        scene
            .with_extension("lighting.acaciadata")
            .join("lightmaps")
            .join(format!("{node}.lightmap"))
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(HEADER + self.rgba16_float.len() * 2);
        bytes.extend_from_slice(b"ALMP");
        for value in [1, self.size[0], self.size[1]] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        for value in &self.rgba16_float {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() < HEADER || &bytes[..8] != b"ALMP\x01\0\0\0" {
            return Err("invalid lightmap header");
        }
        let size = [8, 12].map(|at| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()));
        let count = channels(size).ok_or("invalid lightmap dimensions")?;
        if bytes.len() != HEADER + count * 2 {
            return Err("lightmap payload length does not match dimensions");
        }
        Self::new(
            size,
            bytes[HEADER..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|bytes| u16::from_le_bytes(*bytes))
                .collect(),
        )
    }
}

fn channels(size: [u32; 2]) -> Option<usize> {
    size.iter()
        .all(|n| (1..=MAX_LIGHTMAP_SIZE).contains(n))
        .then(|| size[0] as usize * size[1] as usize * LIGHTMAP_COEFFICIENT_LAYERS * 4)
}

pub(crate) struct LightmapDataLoader;
impl AssetLoader for LightmapDataLoader {
    type Asset = LightmapData;
    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        LightmapData::decode(bytes).map_err(|error| AssetError::Deserialize(error.into()))
    }
    fn extensions(&self) -> &[&str] {
        &["lightmap"]
    }
}

#[cfg(test)]
#[path = "tests/lightmap_data.rs"]
mod tests;

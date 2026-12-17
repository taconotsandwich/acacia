use std::path::{Path, PathBuf};

use acacia_core::{Asset, Resource};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use glam::Vec3;
use half::f16;
use uuid::Uuid;

use crate::ProbeVolumeSample;

pub const MAX_LIGHTMAP_SIZE: u32 = 2048;
pub const LIGHTMAP_COEFFICIENT_LAYERS: usize = 4;

/// Indirect diffuse irradiance/pi in four RGBA16Float layers: L0, L1x,
/// L1y, L1z, evaluated with world-space normals. L0 alpha is coverage;
/// filtered coefficients must be divided by filtered coverage before use.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "LightmapDataFields")]
pub struct LightmapData {
    size: [u32; 2],
    rgba16_float: Vec<u16>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct LightmapDataFields {
    size: [u32; 2],
    rgba16_float: Vec<u16>,
}

impl TryFrom<LightmapDataFields> for LightmapData {
    type Error = &'static str;

    fn try_from(value: LightmapDataFields) -> Result<Self, Self::Error> {
        Self::new(value.size, value.rgba16_float)
    }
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

    #[doc(hidden)]
    pub fn from_samples(size: [u32; 2], samples: &[ProbeVolumeSample]) -> Result<Self, &'static str> {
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
                    packed[(layer * texels + index) * 4 + channel] = crate::probe_volume_data::encode_channel(value);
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

    #[doc(hidden)]
    pub fn sample(&self, index: usize) -> Option<ProbeVolumeSample> {
        let texels = (self.size[0] * self.size[1]) as usize;
        if index >= texels {
            return None;
        }
        let layer = |layer| {
            let at = (layer * texels + index) * 4;
            let rgb = Vec3::from_array([0, 1, 2].map(|c| f32::from(f16::from_bits(self.rgba16_float[at + c]))));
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
        scene.with_extension(format!("lighting-lightmap-{node}.acaciadata"))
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

fn channels(size: [u32; 2]) -> Option<usize> {
    size.iter()
        .all(|n| (1..=MAX_LIGHTMAP_SIZE).contains(n))
        .then(|| size[0] as usize * size[1] as usize * LIGHTMAP_COEFFICIENT_LAYERS * 4)
}

pub(crate) struct LightmapDataLoader;
impl AssetLoader for LightmapDataLoader {
    type Asset = LightmapData;
    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        LightmapData::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))
    }
    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

#[cfg(test)]
#[path = "tests/lightmap_data.rs"]
mod tests;

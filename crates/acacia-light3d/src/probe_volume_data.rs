use acacia_core::{Asset, Resource};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use glam::{Vec3, Vec4};
use half::f16;
use std::path::{Path, PathBuf};
use uuid::Uuid;

use crate::probe_volume::MAX_PROBES_PER_AXIS;

/// Rgba16Float texels each probe stores.
pub const PROBE_VOLUME_TEXELS_PER_PROBE: usize = 5;
const HEADER: usize = 20;

/// One baked probe. A white Lambertian surface facing the unit normal `n`
/// reflects `l0 + l1[0] n.x + l1[1] n.y + l1[2] n.z` in cd/m^2: the L1
/// spherical-harmonic irradiance divided by pi.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ProbeVolumeSample {
    pub l0: Vec3,
    pub l1: [Vec3; 3],
    /// How far the probe can be trusted, from 0 (inside geometry) to 1.
    pub validity: f32,
    /// Folded directional sky visibility: L0, L1x, L1y, L1z. Evaluate
    /// against [1, normal.x, normal.y, normal.z] and clamp to [0, 1].
    pub sky_visibility: [f32; 4],
}

/// A probe volume's baked probes as Rgba16Float texels in five blocks of
/// one texel per probe (x fastest, then y, then z): `l0.rgb, validity`,
/// then `l1[0].rgb, 0`, `l1[1].rgb, 0`, `l1[2].rgb, 0`, and
/// the four folded sky-visibility coefficients.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeVolumeData {
    counts: [u32; 3],
    rgba16_float: Vec<u16>,
}

impl Resource for ProbeVolumeData {}
impl Asset for ProbeVolumeData {
    const TYPE_NAME: &'static str = "acacia.light3d.probevolumedata";
}

impl ProbeVolumeData {
    pub fn new(counts: [u32; 3], rgba16_float: Vec<u16>) -> Result<Self, &'static str> {
        if channel_count(counts) != Some(rgba16_float.len()) {
            return Err("invalid probe volume counts or texel length");
        }
        Ok(Self {
            counts,
            rgba16_float,
        })
    }

    /// Pack `samples`, x fastest, clamping each value to the Rgba16Float
    /// range and replacing NaN with zero.
    pub fn from_samples(
        counts: [u32; 3],
        samples: &[ProbeVolumeSample],
    ) -> Result<Self, &'static str> {
        let probes = probe_count(counts).ok_or("invalid probe volume counts")?;
        if samples.len() != probes {
            return Err("probe sample count does not match the volume's counts");
        }
        let mut channels = vec![0; probes * PROBE_VOLUME_TEXELS_PER_PROBE * 4];
        for (index, sample) in samples.iter().enumerate() {
            let texels = [
                sample.l0.extend(sample.validity),
                sample.l1[0].extend(0.0),
                sample.l1[1].extend(0.0),
                sample.l1[2].extend(0.0),
                Vec4::from_array(sample.sky_visibility),
            ];
            for (block, texel) in texels.iter().enumerate() {
                let at = (block * probes + index) * 4;
                for (channel, value) in texel.to_array().into_iter().enumerate() {
                    channels[at + channel] = encode_channel(value);
                }
            }
        }
        Self::new(counts, channels)
    }

    /// Probes along x, y and z.
    pub fn counts(&self) -> [u32; 3] {
        self.counts
    }
    pub fn probe_count(&self) -> usize {
        self.rgba16_float.len() / (PROBE_VOLUME_TEXELS_PER_PROBE * 4)
    }
    pub fn rgba16_float(&self) -> &[u16] {
        &self.rgba16_float
    }

    /// The probe at `index` (x fastest), or `None` past the last probe.
    pub fn sample(&self, index: usize) -> Option<ProbeVolumeSample> {
        let probes = self.probe_count();
        if index >= probes {
            return None;
        }
        let texel = |block: usize| {
            let at = (block * probes + index) * 4;
            let [r, g, b, a] = [0, 1, 2, 3].map(|c| f16::from_bits(self.rgba16_float[at + c]));
            (Vec3::new(r.into(), g.into(), b.into()), f32::from(a))
        };
        let (l0, validity) = texel(0);
        Some(ProbeVolumeSample {
            l0,
            l1: [texel(1).0, texel(2).0, texel(3).0],
            validity,
            sky_visibility: texel(4).0.extend(texel(4).1).to_array(),
        })
    }

    pub fn baked_path(scene: &Path, node: Uuid) -> PathBuf {
        scene
            .with_extension("lighting.acaciadata")
            .join("probes")
            .join(format!("{node}.probes"))
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(HEADER + self.rgba16_float.len() * 2);
        bytes.extend_from_slice(b"APRV");
        for value in [2, self.counts[0], self.counts[1], self.counts[2]] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        for value in &self.rgba16_float {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() < HEADER || &bytes[..8] != b"APRV\x02\0\0\0" {
            return Err("invalid probe volume header");
        }
        let counts =
            [8, 12, 16].map(|at| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()));
        let count = channel_count(counts).ok_or("invalid probe volume counts")?;
        if bytes.len() != HEADER + count * 2 {
            return Err("probe volume texel length does not match its counts");
        }
        Self::new(
            counts,
            bytes[HEADER..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|value| u16::from_le_bytes(*value))
                .collect(),
        )
    }
}

pub(crate) fn encode_channel(value: f32) -> u16 {
    let value = if value.is_nan() { 0.0 } else { value };
    f16::from_f32(value.clamp(f16::MIN.into(), f16::MAX.into())).to_bits()
}

fn probe_count(counts: [u32; 3]) -> Option<usize> {
    counts
        .iter()
        .all(|count| (2..=MAX_PROBES_PER_AXIS).contains(count))
        .then(|| counts.iter().map(|&count| count as usize).product())
}

fn channel_count(counts: [u32; 3]) -> Option<usize> {
    probe_count(counts).map(|probes| probes * PROBE_VOLUME_TEXELS_PER_PROBE * 4)
}

pub(crate) struct ProbeVolumeDataLoader;
impl AssetLoader for ProbeVolumeDataLoader {
    type Asset = ProbeVolumeData;
    fn load(&self, bytes: &[u8], _: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        ProbeVolumeData::decode(bytes).map_err(|error| AssetError::Deserialize(error.into()))
    }
    fn extensions(&self) -> &[&str] {
        &["probes"]
    }
}

#[cfg(test)]
#[path = "tests/probe_volume_data/mod.rs"]
mod tests;

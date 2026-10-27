//! Baked probe volumes in one compact read-only storage allocation.

use bytemuck::{Pod, Zeroable};
use glam::{Affine3A, Quat, Vec3};

use crate::probe_volume_data::PROBE_VOLUME_TEXELS_PER_PROBE;
use crate::{ProbeVolume, ProbeVolumeData};

mod gpu;
pub use gpu::ProbeVolumeAtlasGpu;

pub const MAX_PROBE_VOLUMES: usize = 8;

#[derive(Debug, Clone, Copy)]
pub struct ProbeVolumeAtlasEntry<'a> {
    pub position: Vec3,
    pub rotation: Quat,
    pub volume: &'a ProbeVolume,
    pub data: &'a ProbeVolumeData,
}

/// Coordinates and compact block-major addressing for one volume.
#[repr(C, align(16))]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct GpuProbeVolume {
    pub world_to_local: [[f32; 4]; 3],
    pub half_size_blend: [f32; 4],
    /// Counts along xyz, then this volume's first payload texel.
    pub counts_offset: [u32; 4],
    /// Row, slice and coefficient-block strides; signed priority bits.
    pub strides_priority: [u32; 4],
}

#[repr(C, align(16))]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct GpuProbeVolumeTable {
    pub count: u32,
    pub payload_texels: u32,
    pub _pad: [u32; 2],
    pub volumes: [GpuProbeVolume; MAX_PROBE_VOLUMES],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeVolumeAtlasError {
    TooManyVolumes(usize),
    InvalidVolume(usize),
    NonfiniteData(usize),
    CountsMismatch {
        entry: usize,
        volume: [u32; 3],
        data: [u32; 3],
    },
}

impl std::fmt::Display for ProbeVolumeAtlasError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooManyVolumes(count) => write!(
                f,
                "{count} probe volumes exceed the limit of {MAX_PROBE_VOLUMES}"
            ),
            Self::InvalidVolume(entry) => {
                write!(f, "probe volume {entry} has an invalid transform or size")
            }
            Self::NonfiniteData(entry) => {
                write!(f, "probe volume {entry} contains nonfinite half data")
            }
            Self::CountsMismatch {
                entry,
                volume,
                data,
            } => write!(
                f,
                "probe volume {entry} needs {volume:?} probes but its data holds {data:?}"
            ),
        }
    }
}

impl std::error::Error for ProbeVolumeAtlasError {}

#[derive(Debug, Clone, PartialEq)]
pub struct ProbeVolumeAtlas {
    rgba16_float: Vec<u16>,
    table: GpuProbeVolumeTable,
    lightmaps: Vec<crate::GpuLightmap>,
}

impl ProbeVolumeAtlas {
    pub fn empty() -> Self {
        Self {
            rgba16_float: Vec::new(),
            table: GpuProbeVolumeTable::zeroed(),
            lightmaps: Vec::new(),
        }
    }

    pub fn pack(entries: &[ProbeVolumeAtlasEntry<'_>]) -> Result<Self, ProbeVolumeAtlasError> {
        if entries.len() > MAX_PROBE_VOLUMES {
            return Err(ProbeVolumeAtlasError::TooManyVolumes(entries.len()));
        }
        for (index, entry) in entries.iter().enumerate() {
            if !entry.volume.is_valid()
                || !entry.position.is_finite()
                || !entry.rotation.is_finite()
                || !entry.rotation.is_normalized()
            {
                return Err(ProbeVolumeAtlasError::InvalidVolume(index));
            }
            let volume = entry.volume.probe_counts();
            if volume != entry.data.counts() {
                return Err(ProbeVolumeAtlasError::CountsMismatch {
                    entry: index,
                    volume,
                    data: entry.data.counts(),
                });
            }
            if entry
                .data
                .rgba16_float()
                .iter()
                .any(|bits| bits & 0x7c00 == 0x7c00)
            {
                return Err(ProbeVolumeAtlasError::NonfiniteData(index));
            }
        }
        let mut order: Vec<usize> = (0..entries.len()).collect();
        order.sort_by_key(|&index| std::cmp::Reverse(entries[index].volume.priority));
        let mut atlas = Self::empty();
        atlas.table.count = entries.len() as u32;
        for (slot, index) in order.into_iter().enumerate() {
            let entry = &entries[index];
            let [nx, ny, nz] = entry.data.counts();
            let world_to_local =
                Affine3A::from_rotation_translation(entry.rotation, entry.position).inverse();
            let rows = world_to_local.matrix3.transpose();
            let translation = world_to_local.translation;
            let world_to_local = [
                rows.x_axis.extend(translation.x).to_array(),
                rows.y_axis.extend(translation.y).to_array(),
                rows.z_axis.extend(translation.z).to_array(),
            ];
            if world_to_local
                .iter()
                .flatten()
                .any(|value| !value.is_finite())
            {
                return Err(ProbeVolumeAtlasError::InvalidVolume(index));
            }
            atlas.table.volumes[slot] = GpuProbeVolume {
                world_to_local,
                half_size_blend: (entry.volume.size * 0.5)
                    .extend(entry.volume.blend_distance)
                    .to_array(),
                counts_offset: [nx, ny, nz, atlas.table.payload_texels],
                strides_priority: [nx, nx * ny, nx * ny * nz, entry.volume.priority as u32],
            };
            atlas
                .rgba16_float
                .extend_from_slice(entry.data.rgba16_float());
            atlas.table.payload_texels += nx * ny * nz * PROBE_VOLUME_TEXELS_PER_PROBE as u32;
        }
        Ok(atlas)
    }

    /// Concatenated volume records, each retaining the asset's five half blocks.
    pub fn rgba16_float(&self) -> &[u16] {
        &self.rgba16_float
    }

    pub fn table(&self) -> &GpuProbeVolumeTable {
        &self.table
    }

    /// Lightmap placement records follow the unchanged compact volume half payload.
    pub fn with_lightmaps(
        mut self,
        rows: &[crate::GpuLightmap],
    ) -> Result<Self, acacia_gpu::GpuError> {
        let count = u32::try_from(rows.len())
            .map_err(|_| acacia_gpu::GpuError::Command("too many lightmap records".into()))?;
        let offset = u32::try_from(self.rgba16_float.len() / 4)
            .map_err(|_| acacia_gpu::GpuError::Command("lightmap record offset overflow".into()))?;
        self.table._pad = [count, offset];
        self.lightmaps = rows.to_vec();
        Ok(self)
    }

    /// Includes the table, one minimum runtime-array element and 16-byte padding.
    pub fn buffer_size(&self) -> u64 {
        let size = std::mem::size_of::<GpuProbeVolumeTable>() as u64
            + (self.rgba16_float.len() as u64 * 2
                + self.lightmaps.len() as u64 * std::mem::size_of::<crate::GpuLightmap>() as u64)
                .max(8);
        size.div_ceil(16) * 16
    }

    fn gpu_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.buffer_size() as usize);
        bytes.extend_from_slice(bytemuck::bytes_of(&self.table));
        bytes.extend_from_slice(bytemuck::cast_slice(&self.rgba16_float));
        bytes.extend_from_slice(bytemuck::cast_slice(&self.lightmaps));
        bytes.resize(self.buffer_size() as usize, 0);
        bytes
    }
}

#[cfg(test)]
#[path = "tests/probe_atlas/mod.rs"]
mod tests;

//! The probe-volume atlas: every probe volume's baked probes in one
//! Rgba16Float 3D texture, with a uniform table that places each volume.
//!
//! Volumes are stacked along z in four irradiance slabs, each `slab_depth`
//! deep. Block b < 4 sits at `(x, y, b * slab_depth + z_offset + z)`.
//! Sky visibility sits at `(x + texture_width / 2, y, z_offset + z)`.
//! Sharing the first slab keeps eight 64-deep volumes within 2048 layers.

use acacia_gpu::api::{
    Buffer, BufferDescriptor, TexelCopyTextureInfo, Texture, TextureDescriptor, TextureView,
    TextureViewDescriptor,
};
use acacia_gpu::{
    BufferUsages, Extent3d, GpuDevice, GpuError, Origin3d, TexelCopyBufferLayout, TextureAspect,
    TextureDimension, TextureFormat, TextureUsages,
};
use bytemuck::{Pod, Zeroable};
use glam::{Affine3A, Quat, Vec3};

use crate::probe_volume_data::PROBE_VOLUME_TEXELS_PER_PROBE;
use crate::{ProbeVolume, ProbeVolumeData};

/// The most probe volumes the atlas holds at once.
pub const MAX_PROBE_VOLUMES: usize = 8;

/// Irradiance slabs along z; sky visibility shares the first slab in x.
pub const PROBE_VOLUME_IRRADIANCE_SLABS: u32 = 4;

/// One volume to pack: where its node is and what it baked. The node's
/// scale does not apply to a probe volume.
#[derive(Debug, Clone, Copy)]
pub struct ProbeVolumeAtlasEntry<'a> {
    pub position: Vec3,
    pub rotation: Quat,
    pub volume: &'a ProbeVolume,
    pub data: &'a ProbeVolumeData,
}

/// One volume's row in the uniform table.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct GpuProbeVolume {
    /// The rows of the affine map from world space to the volume's frame,
    /// centred on the box.
    pub world_to_local: [[f32; 4]; 3],
    /// Half the box size, then the blend distance, in metres.
    pub half_size_blend: [f32; 4],
    /// Probes along x, y and z, then the volume's z offset in each slab.
    pub counts_offset: [u32; 4],
}

/// The uniform table: volumes sorted by descending priority.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct GpuProbeVolumeTable {
    pub count: u32,
    /// The depth of one slab: the sum of the volumes' z counts.
    pub slab_depth: u32,
    /// X coordinate where the sky visibility block starts.
    pub sky_x_offset: u32,
    pub _pad: u32,
    pub volumes: [GpuProbeVolume; MAX_PROBE_VOLUMES],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeVolumeAtlasError {
    TooManyVolumes(usize),
    InvalidVolume(usize),
    /// The entry's data was baked for different probe counts.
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
                "{count} probe volumes exceed the atlas limit of {MAX_PROBE_VOLUMES}"
            ),
            Self::InvalidVolume(entry) => write!(f, "probe volume {entry} has an invalid size"),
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

/// The packed texels and table, ready to upload.
#[derive(Debug, Clone, PartialEq)]
pub struct ProbeVolumeAtlas {
    extent: [u32; 3],
    rgba16_float: Vec<u16>,
    table: GpuProbeVolumeTable,
}

impl ProbeVolumeAtlas {
    /// An atlas with no volumes: one zero texel per block.
    pub fn empty() -> Self {
        Self {
            extent: [2, 1, 4],
            rgba16_float: vec![0; 2 * 4 * 4],
            table: GpuProbeVolumeTable {
                slab_depth: 1,
                sky_x_offset: 1,
                ..Zeroable::zeroed()
            },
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
        }
        if entries.is_empty() {
            return Ok(Self::empty());
        }
        let mut order: Vec<usize> = (0..entries.len()).collect();
        order.sort_by_key(|&index| std::cmp::Reverse(entries[index].volume.priority));
        let base_width = entries.iter().map(|e| e.data.counts()[0]).max().unwrap();
        let width = base_width * 2;
        let height = entries.iter().map(|e| e.data.counts()[1]).max().unwrap();
        let slab_depth: u32 = entries.iter().map(|e| e.data.counts()[2]).sum();
        let blocks = PROBE_VOLUME_TEXELS_PER_PROBE as u32;
        let mut rgba16_float =
            vec![0; (width * height * slab_depth * PROBE_VOLUME_IRRADIANCE_SLABS) as usize * 4];
        let mut table = GpuProbeVolumeTable {
            count: entries.len() as u32,
            slab_depth,
            sky_x_offset: base_width,
            ..Zeroable::zeroed()
        };
        let mut z_offset = 0;
        for (slot, &index) in order.iter().enumerate() {
            let entry = &entries[index];
            let [nx, ny, nz] = entry.data.counts();
            let probes = entry.data.probe_count();
            let source = entry.data.rgba16_float();
            for block in 0..blocks {
                for z in 0..nz {
                    for y in 0..ny {
                        let from = (block as usize * probes + ((z * ny + y) * nx) as usize) * 4;
                        let atlas_z =
                            (block % PROBE_VOLUME_IRRADIANCE_SLABS) * slab_depth + z_offset + z;
                        let atlas_x = if block == PROBE_VOLUME_IRRADIANCE_SLABS {
                            base_width
                        } else {
                            0
                        };
                        let to = (((atlas_z * height + y) * width + atlas_x) as usize) * 4;
                        let row = nx as usize * 4;
                        rgba16_float[to..to + row].copy_from_slice(&source[from..from + row]);
                    }
                }
            }
            let world_to_local =
                Affine3A::from_rotation_translation(entry.rotation, entry.position).inverse();
            let rows = world_to_local.matrix3.transpose();
            let translation = world_to_local.translation;
            table.volumes[slot] = GpuProbeVolume {
                world_to_local: [
                    rows.x_axis.extend(translation.x).to_array(),
                    rows.y_axis.extend(translation.y).to_array(),
                    rows.z_axis.extend(translation.z).to_array(),
                ],
                half_size_blend: (entry.volume.size * 0.5)
                    .extend(entry.volume.blend_distance)
                    .to_array(),
                counts_offset: [nx, ny, nz, z_offset],
            };
            z_offset += nz;
        }
        Ok(Self {
            extent: [width, height, slab_depth * PROBE_VOLUME_IRRADIANCE_SLABS],
            rgba16_float,
            table,
        })
    }

    /// Texels along x, y and z.
    pub fn extent(&self) -> [u32; 3] {
        self.extent
    }
    pub fn rgba16_float(&self) -> &[u16] {
        &self.rgba16_float
    }
    pub fn table(&self) -> &GpuProbeVolumeTable {
        &self.table
    }
}

/// The atlas on the GPU: a persistent 3D texture and its table buffer.
pub struct ProbeVolumeAtlasGpu {
    texture: Texture,
    view: TextureView,
    table: Buffer,
}

impl ProbeVolumeAtlasGpu {
    pub fn new(gpu: &GpuDevice, atlas: &ProbeVolumeAtlas) -> Result<Self, GpuError> {
        let (texture, view) = create_texture(gpu, atlas.extent)?;
        let table = gpu.create_buffer(&BufferDescriptor {
            label: Some("probe_volume_table"),
            size: std::mem::size_of::<GpuProbeVolumeTable>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
        })?;
        let gpu_atlas = Self {
            texture,
            view,
            table,
        };
        gpu_atlas.write(gpu, atlas)?;
        Ok(gpu_atlas)
    }

    /// Replace the contents with `atlas`, growing or shrinking the texture
    /// when its extent changes.
    pub fn upload(&mut self, gpu: &GpuDevice, atlas: &ProbeVolumeAtlas) -> Result<(), GpuError> {
        let [width, height, depth] = atlas.extent;
        let size = self.texture.size();
        if (size.width, size.height, size.depth_or_array_layers) != (width, height, depth) {
            (self.texture, self.view) = create_texture(gpu, atlas.extent)?;
        }
        self.write(gpu, atlas)
    }

    pub fn texture(&self) -> &Texture {
        &self.texture
    }
    pub fn view(&self) -> &TextureView {
        &self.view
    }
    pub fn table(&self) -> &Buffer {
        &self.table
    }

    fn write(&self, gpu: &GpuDevice, atlas: &ProbeVolumeAtlas) -> Result<(), GpuError> {
        let [width, height, depth] = atlas.extent;
        gpu.write_texture(
            TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            bytemuck::cast_slice(&atlas.rgba16_float),
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 8),
                rows_per_image: Some(height),
            },
            extent(width, height, depth),
        )?;
        gpu.write_buffer(&self.table, 0, bytemuck::bytes_of(&atlas.table))?;
        Ok(())
    }
}

fn create_texture(
    gpu: &GpuDevice,
    [width, height, depth]: [u32; 3],
) -> Result<(Texture, TextureView), GpuError> {
    let texture = gpu.create_texture(&TextureDescriptor {
        label: Some("probe_volume_atlas"),
        size: extent(width, height, depth),
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D3,
        format: TextureFormat::Rgba16Float,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::COPY_SRC,
        view_formats: &[],
    })?;
    let view = texture.create_view(&TextureViewDescriptor {
        label: Some("probe_volume_atlas_view"),
        ..Default::default()
    });
    Ok((texture, view))
}

fn extent(width: u32, height: u32, depth: u32) -> Extent3d {
    Extent3d {
        width,
        height,
        depth_or_array_layers: depth,
    }
}

#[cfg(test)]
#[path = "tests/probe_atlas/mod.rs"]
mod tests;

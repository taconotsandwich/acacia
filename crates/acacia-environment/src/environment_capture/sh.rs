//! The captured cube's irradiance projected to L2 spherical harmonics after
//! each capture, into the coefficients the scene's lighting reads
//! (`shaders/sky/capture_sh.wgsl`).

use acacia_gpu::api::*;
use acacia_gpu::GpuDevice;
use acacia_light3d::ENVIRONMENT_SH_COEFFICIENTS;
use acacia_shader::{ShaderError, ShaderLibrary};

use super::gpu::{capture_pipeline, sampler_entry, CAPTURE_SIZE};

/// The texels across each side of the tile one workgroup of the first step
/// sums, and the tiles across each face of the captured cube.
const TILE_TEXELS: u32 = 16;
const TILES: u32 = CAPTURE_SIZE.div_ceil(TILE_TEXELS);

/// The bytes of one set of coefficients: a `vec4<f32>` each.
const SH_BYTES: u64 = (ENVIRONMENT_SH_COEFFICIENTS * 16) as u64;

pub(super) struct ShProjection {
    /// The first step, which sums each tile, and the second, which sums the
    /// tiles into the coefficients.
    tiles: ComputePipeline,
    sum: ComputePipeline,
    group: BindGroup,
    pub(super) coefficients: Buffer,
}

impl ShProjection {
    /// The projection of `cube`, the captured cube.
    pub(super) fn new(
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        cube: &Texture,
    ) -> Result<Self, ShaderError> {
        let layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("environment sh"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::COMPUTE,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                sampler_entry(1),
                storage_entry(2),
                storage_entry(3),
            ],
        })?;
        let faces = cube.create_view(&TextureViewDescriptor {
            label: Some("environment sh capture"),
            dimension: Some(TextureViewDimension::D2Array),
            array_layer_count: Some(6),
            ..Default::default()
        });
        let nearest = gpu.create_sampler(&SamplerDescriptor {
            label: Some("environment sh capture"),
            ..Default::default()
        })?;
        let tiles = gpu.create_buffer(&BufferDescriptor {
            label: Some("environment sh tiles"),
            size: u64::from(TILES * TILES * 6) * SH_BYTES,
            usage: BufferUsages::STORAGE,
        })?;
        let coefficients = gpu.create_buffer(&BufferDescriptor {
            label: Some("environment sh"),
            size: SH_BYTES,
            usage: BufferUsages::STORAGE | BufferUsages::UNIFORM | BufferUsages::COPY_SRC,
        })?;
        let group = gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("environment sh"),
            layout: &layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&faces),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&nearest),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: tiles.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: coefficients.as_entire_binding(),
                },
            ],
        })?;
        Ok(Self {
            tiles: capture_pipeline(gpu, library, "sky_capture_sh", "cs_tiles", &layout)?,
            sum: capture_pipeline(gpu, library, "sky_capture_sh", "cs_sum", &layout)?,
            group,
            coefficients,
        })
    }

    /// Record the projection of the cube as it stands.
    pub(super) fn dispatch(&self, pass: &mut ComputePass<'_>) {
        pass.set_pipeline(&self.tiles);
        pass.set_bind_group(0, &self.group, &[]);
        pass.dispatch_workgroups(TILES, TILES, 6);
        pass.set_pipeline(&self.sum);
        pass.set_bind_group(0, &self.group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
}

fn storage_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only: false },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

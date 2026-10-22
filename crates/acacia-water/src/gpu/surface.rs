//! What the water shader reads of one surface: where it rests, its wave
//! cascades and the slopes of the waves each carries.

use std::f32::consts::{PI, TAU};

use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBindingType,
    BufferDescriptor, BufferUsages, CommandEncoder, ShaderStages, TextureSampleType,
    TextureViewDescriptor, TextureViewDimension,
};
use acacia_gpu::{GpuDevice, GpuError};
use bytemuck::Zeroable;
use glam::Vec3;

use super::GpuWaveField;
use crate::{WaterSurface, OCEAN_CASCADES};

/// The shortest wave that still roughens the water, m: capillary ripples
/// finer than this barely tilt it.
const SHORTEST_ROUGHENING_WAVE: f32 = 0.02;

/// The surface uniforms, as `SurfaceUniforms` in `water/surface.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct SurfaceUniforms {
    origin: [f32; 3],
    tail_slope_variance: f32,
    patch_sizes: [f32; 4],
    resolutions: [u32; 4],
    shortest_waves: [f32; 4],
    slope_variances: [f32; 4],
    absorption: [f32; 4],
    scattering: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<SurfaceUniforms>() == 112);

impl SurfaceUniforms {
    /// The waves of `authored` as the cascades of `field` carry them.
    fn waves(authored: &WaterSurface, field: &GpuWaveField) -> Self {
        let spectrum = authored.spectrum();
        let slope_variance = |low, high| spectrum.weighted_height_variance(low, high, |k| k * k);
        let mut uniforms = Self::zeroed();
        let mut finest = 0.0;
        for (index, (cascade, gpu)) in OCEAN_CASCADES.iter().zip(&field.cascades).enumerate() {
            let nyquist = PI * gpu.resolution as f32 / cascade.patch_size;
            let highest = cascade.max_wavenumber.min(nyquist);
            uniforms.patch_sizes[index] = cascade.patch_size;
            uniforms.resolutions[index] = gpu.resolution;
            uniforms.shortest_waves[index] = TAU / highest;
            uniforms.slope_variances[index] = slope_variance(cascade.min_wavenumber, highest);
            finest = highest;
        }
        uniforms.tail_slope_variance = slope_variance(finest, TAU / SHORTEST_ROUGHENING_WAVE);
        uniforms
    }

    /// These waves on `authored` resting at `origin`.
    fn placed(mut self, authored: &WaterSurface, origin: Vec3) -> Self {
        self.origin = origin.to_array();
        self.absorption = authored.absorption.extend(0.0).to_array();
        self.scattering = authored.scattering.extend(0.0).to_array();
        self
    }
}

/// The layout the water shader reads a surface by, as group 2.
pub(crate) fn surface_layout(gpu: &GpuDevice) -> Result<BindGroupLayout, GpuError> {
    let visibility = ShaderStages::VERTEX | ShaderStages::FRAGMENT;
    let cascade = |binding| BindGroupLayoutEntry {
        binding,
        visibility,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: false },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("water surface"),
        entries: &[
            BindGroupLayoutEntry {
                binding: 0,
                visibility,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            cascade(1),
            cascade(2),
            cascade(3),
            cascade(4),
        ],
    })
}

/// One surface bound for the water shader.
pub(crate) struct SurfaceBinding {
    uniforms: Buffer,
    waves: SurfaceUniforms,
    pub(crate) group: BindGroup,
}

impl SurfaceBinding {
    pub(crate) fn new(
        gpu: &GpuDevice,
        layout: &BindGroupLayout,
        authored: &WaterSurface,
        field: &GpuWaveField,
    ) -> Result<Self, GpuError> {
        let uniforms = gpu.create_buffer(&BufferDescriptor {
            label: Some("water surface"),
            size: std::mem::size_of::<SurfaceUniforms>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        })?;
        let views: Vec<_> = field
            .cascades
            .iter()
            .map(|cascade| {
                cascade
                    .texture
                    .create_view(&TextureViewDescriptor::default())
            })
            .collect();
        let mut entries = vec![BindGroupEntry {
            binding: 0,
            resource: uniforms.as_entire_binding(),
        }];
        entries.extend(views.iter().zip(1..).map(|(view, binding)| BindGroupEntry {
            binding,
            resource: BindingResource::TextureView(view),
        }));
        let group = gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("water surface"),
            layout,
            entries: &entries,
        })?;
        Ok(Self {
            waves: SurfaceUniforms::waves(authored, field),
            uniforms,
            group,
        })
    }

    /// Record the uniforms of `authored` resting at `origin`.
    pub(crate) fn write(
        &self,
        encoder: &mut CommandEncoder,
        authored: &WaterSurface,
        origin: Vec3,
    ) {
        let uniforms = self.waves.placed(authored, origin);
        encoder.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
    }
}

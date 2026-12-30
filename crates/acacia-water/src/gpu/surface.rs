//! What the water shader reads of one surface: where it rests and what it
//! covers, its wave cascades, the slopes of the waves each carries and
//! where it foams.

use std::f32::consts::{PI, SQRT_2, TAU};

use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, CommandEncoder,
};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDescriptor, BufferUsages,
    ShaderStages, TextureSampleType, TextureViewDescriptor, TextureViewDimension,
};
use bytemuck::Zeroable;
use glam::Vec3;

use super::GpuWaveField;
use crate::{OCEAN_CASCADES, WaterKind, WaterSurface};

/// The shortest wave that still roughens the water, m: capillary ripples
/// finer than this barely tilt it.
const SHORTEST_ROUGHENING_WAVE: f32 = 0.02;
/// The foam threshold of water that never foams: below any Jacobian the
/// waves reach.
const FOAMLESS: f32 = -1000.0;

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
    absorption: [f32; 3],
    foam_threshold: f32,
    scattering: [f32; 3],
    choppiness: f32,
    half_footprint: [f32; 2],
    layer_mask: u32,
    _padding: u32,
    previous_origin: [f32; 3],
    _previous_padding: f32,
}

const _: () = assert!(std::mem::size_of::<SurfaceUniforms>() == 144);

impl SurfaceUniforms {
    /// The waves of `authored` as the cascades of `field` carry them.
    fn waves(authored: &WaterSurface, field: &GpuWaveField) -> Self {
        let spectrum = authored.wave_spectrum();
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
        uniforms.choppiness = authored.choppiness;
        uniforms.foam_threshold = foam_threshold(authored, uniforms.slope_variances.iter().sum());
        uniforms
    }

    /// These waves on `authored` resting at `origin`, over what it covers.
    fn placed(mut self, authored: &WaterSurface, origin: Vec3, previous_origin: Vec3, layer_mask: u32) -> Self {
        self.origin = origin.to_array();
        self.previous_origin = previous_origin.to_array();
        self.absorption = authored.absorption.to_array();
        self.scattering = authored.scattering.to_array();
        self.layer_mask = layer_mask;
        // An ocean covers the whole plane.
        self.half_footprint = match authored.kind {
            WaterKind::Ocean => [f32::MAX; 2],
            WaterKind::Lake => (authored.footprint * 0.5).to_array(),
        };
        self
    }
}

/// The Jacobian of the cascades' sideways motion under which `authored`
/// foams, given the slope variance of the waves they carry.
///
/// To first order the Jacobian is one plus choppiness times the
/// divergence of the waves' pull, normally distributed about one with
/// choppiness squared times their slope variance. The threshold is the one
/// it falls under as often as whitecaps cover the open sea under the wind.
fn foam_threshold(authored: &WaterSurface, slope_variance: f32) -> f32 {
    let coverage = whitecap_coverage(authored.wind_speed);
    let deviation = authored.choppiness * slope_variance.sqrt();
    if coverage <= 0.0 || deviation <= 0.0 {
        return FOAMLESS;
    }
    1.0 + deviation * normal_quantile(coverage)
}

/// The fraction of the open sea whitecaps cover under a wind of
/// `wind_speed` m/s ten metres up (Monahan and O'Muircheartaigh, 1980).
fn whitecap_coverage(wind_speed: f32) -> f32 {
    (3.84e-6 * wind_speed.max(0.0).powf(3.41)).min(1.0)
}

/// The probability a standard normal variable falls under `z`, through
/// Abramowitz and Stegun's 7.1.26 error function (within 1.5e-7), as
/// `normal_cdf` in `water/surface.wgsl`.
fn normal_cdf(z: f32) -> f32 {
    let x = z.abs() / SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * x);
    let series = t * (0.254_829_6 + t * (-0.284_496_7 + t * (1.421_414 + t * (-1.453_152 + t * 1.061_405))));
    let erf = 1.0 - series * (-x * x).exp();
    0.5 * (1.0 + erf.copysign(z))
}

/// The value a standard normal variable falls under with probability `p`,
/// by bisection.
fn normal_quantile(p: f32) -> f32 {
    let (mut low, mut high) = (-8.0_f32, 8.0_f32);
    for _ in 0..40 {
        let middle = 0.5 * (low + high);
        if normal_cdf(middle) < p {
            low = middle;
        } else {
            high = middle;
        }
    }
    0.5 * (low + high)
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
    gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(vec![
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
            cascade(5),
            cascade(6),
            cascade(7),
            cascade(8),
        ])
        .with_label("water surface"),
    )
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
        let uniforms = gpu.create_buffer(&BufferDescriptor::labeled(
            "water surface",
            std::mem::size_of::<SurfaceUniforms>() as u64,
            BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        ))?;
        let views: Vec<_> = field
            .cascades
            .iter()
            .map(|cascade| &cascade.texture)
            .chain(field.cascades.iter().map(|cascade| &cascade.previous_texture))
            .map(|texture| texture.create_view(&TextureViewDescriptor::default()))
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
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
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
        previous_origin: Vec3,
        layer_mask: u32,
    ) {
        let uniforms = self.waves.placed(authored, origin, previous_origin, layer_mask);
        encoder.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
    }
}

#[cfg(test)]
#[path = "../tests/gpu/surface/mod.rs"]
mod tests;

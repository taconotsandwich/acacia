use std::collections::BTreeSet;

use acacia_core::FilterMode;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, FragmentState,
    PipelineLayoutDescriptor, RenderPass, RenderPipeline, RenderPipelineDescriptor, ShaderModuleDescriptor,
    VertexState,
};
use acacia_gpu::{GpuDevice, GpuError, GpuTextureId, TextureStore};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDescriptor, BufferUsages,
    ColorTargetState, ColorWrites, Extent3d, MultisampleState, PrimitiveState, PrimitiveTopology, SamplerBindingType,
    SamplerDescriptor, ShaderStages, TextureDimension, TextureFormat, TextureSampleType, TextureUsages,
    TextureViewDimension,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use super::sky_view::GpuSkyView;
use crate::AtmosphereMedium;

/// The transmittance table: distance to the top of the atmosphere along x,
/// altitude along y.
pub(crate) const TRANSMITTANCE_SIZE: Extent3d = Extent3d {
    width: 256,
    height: 64,
    depth_or_array_layers: 1,
};

/// The multi-scattering table: sun zenith cosine along x, altitude along y.
pub(crate) const MULTISCATTERING_SIZE: Extent3d = Extent3d {
    width: 32,
    height: 32,
    depth_or_array_layers: 1,
};

/// The sky-view table: longitude around the view along x, the angle from
/// the zenith along y.
pub(crate) const SKY_VIEW_SIZE: Extent3d = Extent3d {
    width: 192,
    height: 108,
    depth_or_array_layers: 1,
};

pub(crate) const LUT_FORMAT: TextureFormat = TextureFormat::Rgba16Float;

/// The medium as the shaders read it. Matches `Atmosphere` in
/// `shaders/sky/atmosphere.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GpuAtmosphere {
    rayleigh_scattering: [f32; 3],
    bottom_radius: f32,
    mie_scattering: [f32; 3],
    top_radius: f32,
    mie_absorption: [f32; 3],
    rayleigh_scale_height: f32,
    ozone_absorption: [f32; 3],
    mie_scale_height: f32,
    ground_albedo: [f32; 3],
    mie_anisotropy: f32,
    ozone_peak_altitude: f32,
    ozone_half_width: f32,
    _pad: [f32; 2],
}

const _: () = assert!(std::mem::size_of::<GpuAtmosphere>() == 96);

impl From<&AtmosphereMedium> for GpuAtmosphere {
    fn from(medium: &AtmosphereMedium) -> Self {
        Self {
            rayleigh_scattering: medium.rayleigh_scattering.to_array(),
            bottom_radius: medium.bottom_radius,
            mie_scattering: medium.mie_scattering.to_array(),
            top_radius: medium.top_radius,
            mie_absorption: medium.mie_absorption.to_array(),
            rayleigh_scale_height: medium.rayleigh_scale_height,
            ozone_absorption: medium.ozone_absorption.to_array(),
            mie_scale_height: medium.mie_scale_height,
            ground_albedo: medium.ground_albedo.to_array(),
            mie_anisotropy: medium.mie_anisotropy,
            ozone_peak_altitude: medium.ozone_peak_altitude,
            ozone_half_width: 0.5 * medium.ozone_width,
            _pad: [0.0; 2],
        }
    }
}

/// The tables' textures and the pipelines that fill them, made once for a
/// device. The sky-view table belongs to each view's graph; its inputs are
/// written for each view before the view's graph is built.
pub(crate) struct LutGpu {
    pub(super) aerial: super::aerial::AerialGpu,
    pub(crate) transmittance: GpuTextureId,
    pub(crate) multiscattering: GpuTextureId,
    pub(crate) params: Buffer,
    pub(super) view: Buffer,
    transmittance_pipeline: RenderPipeline,
    transmittance_group: BindGroup,
    multiscattering_pipeline: RenderPipeline,
    multiscattering_group: BindGroup,
    sky_view_pipeline: RenderPipeline,
    sky_view_group: BindGroup,
}

impl LutGpu {
    pub(crate) fn new(
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        textures: &mut TextureStore,
    ) -> Result<Self, ShaderError> {
        let params = uniform_buffer(gpu, "atmosphere", std::mem::size_of::<GpuAtmosphere>())?;
        let view = uniform_buffer(gpu, "atmosphere sky view", std::mem::size_of::<GpuSkyView>())?;
        let transmittance = create_lut(gpu, textures, "atmosphere transmittance", TRANSMITTANCE_SIZE);
        let multiscattering = create_lut(gpu, textures, "atmosphere multi-scattering", MULTISCATTERING_SIZE);

        let transmittance_layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![uniform_entry(0)]).with_label("atmosphere transmittance"),
        )?;
        let multiscattering_layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![uniform_entry(0), table_entry(1), sampler_entry(2)])
                .with_label("atmosphere multi-scattering"),
        )?;
        let sky_view_layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                uniform_entry(0),
                uniform_entry(1),
                table_entry(2),
                table_entry(3),
                sampler_entry(4),
            ])
            .with_label("atmosphere sky view"),
        )?;
        let sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("atmosphere tables".into()),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        })?;

        let transmittance_group = gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("atmosphere transmittance"),
            layout: &transmittance_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: params.as_entire_binding(),
            }],
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
        })?;
        let multiscattering_group = gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("atmosphere multi-scattering"),
            layout: &multiscattering_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(textures.view(transmittance)?),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&sampler),
                },
            ],
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
        })?;
        let sky_view_group = gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("atmosphere sky view"),
            layout: &sky_view_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: view.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(textures.view(transmittance)?),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::TextureView(textures.view(multiscattering)?),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::Sampler(&sampler),
                },
            ],
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
        })?;

        Ok(Self {
            aerial: super::aerial::AerialGpu::new(gpu, library)?,
            transmittance,
            multiscattering,
            transmittance_pipeline: lut_pipeline(gpu, library, "sky_transmittance_lut", &transmittance_layout)?,
            transmittance_group,
            multiscattering_pipeline: lut_pipeline(gpu, library, "sky_multiscattering_lut", &multiscattering_layout)?,
            multiscattering_group,
            sky_view_pipeline: lut_pipeline(gpu, library, "sky_view_lut", &sky_view_layout)?,
            sky_view_group,
            params,
            view,
        })
    }

    /// Write `medium` for the next build of the tables to read.
    pub(crate) fn write(&self, gpu: &GpuDevice, medium: &AtmosphereMedium) -> Result<(), GpuError> {
        gpu.write_buffer(&self.params, 0, bytemuck::bytes_of(&GpuAtmosphere::from(medium)))?;
        Ok(())
    }

    pub(crate) fn draw_transmittance(&self, pass: &mut RenderPass<'_>) {
        pass.set_pipeline(&self.transmittance_pipeline);
        pass.set_bind_group(0, &self.transmittance_group, &[]);
        pass.draw(0..3, 0..1);
    }

    pub(crate) fn draw_multiscattering(&self, pass: &mut RenderPass<'_>) {
        pass.set_pipeline(&self.multiscattering_pipeline);
        pass.set_bind_group(0, &self.multiscattering_group, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Write the inputs of the view whose graph is built next.
    pub(crate) fn write_view(&self, gpu: &GpuDevice, view: &GpuSkyView) -> Result<(), GpuError> {
        gpu.write_buffer(&self.view, 0, bytemuck::bytes_of(view))?;
        Ok(())
    }

    pub(crate) fn draw_sky_view(&self, pass: &mut RenderPass<'_>) {
        pass.set_pipeline(&self.sky_view_pipeline);
        pass.set_bind_group(0, &self.sky_view_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn uniform_buffer(gpu: &GpuDevice, label: &str, size: usize) -> Result<Buffer, GpuError> {
    gpu.create_buffer(&BufferDescriptor::labeled(
        label,
        size as u64,
        BufferUsages::UNIFORM | BufferUsages::COPY_DST,
    ))
}

pub(super) fn uniform_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

pub(super) fn table_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

pub(super) fn sampler_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Sampler(SamplerBindingType::Filtering),
        count: None,
    }
}

fn create_lut(gpu: &GpuDevice, textures: &mut TextureStore, label: &str, size: Extent3d) -> GpuTextureId {
    textures.create(
        gpu,
        &acacia_rhi::TextureDescriptor::new(
            size,
            TextureDimension::D2,
            LUT_FORMAT,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
        )
        .with_label(label),
    )
}

/// A fullscreen pipeline that fills one table from the variant `name`.
fn lut_pipeline(
    gpu: &GpuDevice,
    library: &ShaderLibrary,
    name: &str,
    layout: &BindGroupLayout,
) -> Result<RenderPipeline, ShaderError> {
    let package = library.package(&VariantKey::new(name, BTreeSet::new()))?;
    let module = gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some(name),
        package,
    })?;
    let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(name),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    })?;
    Ok(gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(name),
        layout: Some(&pipeline_layout),
        vertex: VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            targets: &[Some(ColorTargetState {
                format: LUT_FORMAT,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })?)
}

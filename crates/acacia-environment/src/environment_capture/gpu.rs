//! The capture's pipelines, its cube and the image-based lighting it is
//! filtered and projected into, made once for a device.

use std::collections::BTreeSet;

use acacia_gpu::api::*;
use acacia_gpu::{GpuDevice, GpuError, TextureStore};
use acacia_light3d::{
    IblBrdfLut, IblDiffuseIrradiance, IblFilter, IblFilterTargets, IblPrefilteredEnv,
    PREFILTER_BASE_SIZE,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use super::sh::ShProjection;
use crate::atmosphere_luts::{GpuSkyView, LutGpu};

/// The texels across each face of the captured cube: those of the
/// prefiltered environment's sharpest mip.
pub(super) const CAPTURE_SIZE: u32 = PREFILTER_BASE_SIZE;

/// The texels across each side of the captures' workgroups.
const WORKGROUP_SIZE: u32 = 8;

/// A cubemap sky's capture uniforms. Matches `CubemapCapture` in
/// `shaders/sky/capture_cubemap.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct GpuCubemapCapture {
    pub(super) rotation_sin: f32,
    pub(super) rotation_cos: f32,
    /// The luminance a face texel of one stands for, in cd/m^2.
    pub(super) luminance: f32,
    /// The source mip whose texels are the capture's size.
    pub(super) lod: f32,
}

/// Which sky a capture reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CaptureKind {
    Atmosphere,
    Cubemap,
}

pub(super) struct CaptureGpu {
    atmosphere_layout: BindGroupLayout,
    atmosphere: ComputePipeline,
    cubemap_layout: BindGroupLayout,
    cubemap: ComputePipeline,
    /// The atmosphere's capture view.
    view: Buffer,
    cubemap_params: Buffer,
    tables_sampler: Sampler,
    cubemap_sampler: Sampler,
    /// The captured cube's six faces, stored into.
    faces: TextureView,
    /// The captured cube, which the tests read before its filtering.
    #[cfg(test)]
    pub(super) cube: Texture,
    filter: IblFilter,
    targets: IblFilterTargets,
    pub(super) prefiltered: IblPrefilteredEnv,
    pub(super) irradiance: IblDiffuseIrradiance,
    pub(super) sh: ShProjection,
}

impl CaptureGpu {
    /// The capture, and the BRDF table its lighting is read with.
    pub(super) fn new(
        gpu: &GpuDevice,
        library: &ShaderLibrary,
    ) -> Result<(Self, IblBrdfLut), ShaderError> {
        let atmosphere_layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("environment capture atmosphere"),
            entries: &[
                uniform_entry(0),
                uniform_entry(1),
                texture_entry(2, TextureViewDimension::D2),
                texture_entry(3, TextureViewDimension::D2),
                sampler_entry(4),
                faces_entry(5),
            ],
        })?;
        let cubemap_layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("environment capture cubemap"),
            entries: &[
                uniform_entry(0),
                texture_entry(1, TextureViewDimension::Cube),
                sampler_entry(2),
                faces_entry(3),
            ],
        })?;
        let tables_sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("environment capture tables"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        let cubemap_sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("environment capture cubemap"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            ..Default::default()
        })?;
        let cube = gpu.create_texture(&TextureDescriptor {
            label: Some("environment capture"),
            size: Extent3d {
                width: CAPTURE_SIZE,
                height: CAPTURE_SIZE,
                depth_or_array_layers: 6,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba16Float,
            usage: TextureUsages::STORAGE_BINDING
                | TextureUsages::TEXTURE_BINDING
                | TextureUsages::COPY_SRC,
            view_formats: &[],
        })?;
        let faces = cube.create_view(&TextureViewDescriptor {
            label: Some("environment capture faces"),
            dimension: Some(TextureViewDimension::D2Array),
            array_layer_count: Some(6),
            ..Default::default()
        });
        let cube_view = cube.create_view(&TextureViewDescriptor {
            label: Some("environment capture cube"),
            dimension: Some(TextureViewDimension::Cube),
            array_layer_count: Some(6),
            ..Default::default()
        });
        let prefiltered = IblPrefilteredEnv::new_empty(gpu)?;
        let irradiance = IblDiffuseIrradiance::new_empty(gpu)?;
        let filter = IblFilter::new(gpu, library)?;
        let targets = filter.targets(gpu, &cube_view, &prefiltered, &irradiance)?;
        let sh = ShProjection::new(gpu, library, &cube)?;
        let capture = Self {
            atmosphere: capture_pipeline(
                gpu,
                library,
                "sky_capture_atmosphere",
                "cs_main",
                &atmosphere_layout,
            )?,
            atmosphere_layout,
            cubemap: capture_pipeline(
                gpu,
                library,
                "sky_capture_cubemap",
                "cs_main",
                &cubemap_layout,
            )?,
            cubemap_layout,
            view: uniform_buffer(
                gpu,
                "environment capture view",
                std::mem::size_of::<GpuSkyView>(),
            )?,
            cubemap_params: uniform_buffer(
                gpu,
                "environment capture cubemap",
                std::mem::size_of::<GpuCubemapCapture>(),
            )?,
            tables_sampler,
            cubemap_sampler,
            faces,
            #[cfg(test)]
            cube,
            filter,
            targets,
            prefiltered,
            irradiance,
            sh,
        };
        Ok((capture, IblBrdfLut::new(gpu, library)?))
    }

    /// The group the atmosphere is captured from `tables` with.
    pub(super) fn atmosphere_group(
        &self,
        gpu: &GpuDevice,
        tables: &LutGpu,
        textures: &TextureStore,
    ) -> Result<BindGroup, GpuError> {
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("environment capture atmosphere"),
            layout: &self.atmosphere_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: tables.params.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: self.view.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(textures.view(tables.transmittance)?),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::TextureView(textures.view(tables.multiscattering)?),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::Sampler(&self.tables_sampler),
                },
                BindGroupEntry {
                    binding: 5,
                    resource: BindingResource::TextureView(&self.faces),
                },
            ],
        })
    }

    /// The group a cubemap sky is captured from `source`, a cube view, with.
    pub(super) fn cubemap_group(
        &self,
        gpu: &GpuDevice,
        source: &TextureView,
    ) -> Result<BindGroup, GpuError> {
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("environment capture cubemap"),
            layout: &self.cubemap_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: self.cubemap_params.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(source),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&self.cubemap_sampler),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::TextureView(&self.faces),
                },
            ],
        })
    }

    /// Write the view the atmosphere is captured from next.
    pub(super) fn write_view(&self, gpu: &GpuDevice, view: &GpuSkyView) -> Result<(), GpuError> {
        gpu.write_buffer(&self.view, 0, bytemuck::bytes_of(view))?;
        Ok(())
    }

    /// Write how a cubemap sky is captured next.
    pub(super) fn write_cubemap(
        &self,
        gpu: &GpuDevice,
        params: &GpuCubemapCapture,
    ) -> Result<(), GpuError> {
        gpu.write_buffer(&self.cubemap_params, 0, bytemuck::bytes_of(params))?;
        Ok(())
    }

    /// Record the capture of the sky `group` reads into the cube, then its
    /// filtering into the image-based lighting and its projection.
    pub(super) fn dispatch(
        &self,
        pass: &mut ComputePass<'_>,
        kind: CaptureKind,
        group: &BindGroup,
    ) {
        pass.set_pipeline(match kind {
            CaptureKind::Atmosphere => &self.atmosphere,
            CaptureKind::Cubemap => &self.cubemap,
        });
        pass.set_bind_group(0, group, &[]);
        let groups = CAPTURE_SIZE.div_ceil(WORKGROUP_SIZE);
        pass.dispatch_workgroups(groups, groups, 6);
        self.filter.dispatch(pass, &self.targets);
        self.sh.dispatch(pass);
    }
}

fn uniform_buffer(gpu: &GpuDevice, label: &str, size: usize) -> Result<Buffer, GpuError> {
    gpu.create_buffer(&BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
    })
}

fn uniform_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn texture_entry(binding: u32, view_dimension: TextureViewDimension) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension,
            multisampled: false,
        },
        count: None,
    }
}

pub(super) fn sampler_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Sampler(SamplerBindingType::Filtering),
        count: None,
    }
}

/// The captured cube's six faces, stored into.
fn faces_entry(binding: u32) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::StorageTexture {
            access: StorageTextureAccess::WriteOnly,
            format: TextureFormat::Rgba16Float,
            view_dimension: TextureViewDimension::D2Array,
        },
        count: None,
    }
}

/// The pipeline of `entry_point` in the shader set `name`, reading one group
/// of `layout`.
pub(super) fn capture_pipeline(
    gpu: &GpuDevice,
    library: &ShaderLibrary,
    name: &str,
    entry_point: &str,
    layout: &BindGroupLayout,
) -> Result<ComputePipeline, ShaderError> {
    let module = gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some(name),
        package: library.package(&VariantKey::new(name, BTreeSet::new()))?,
    })?;
    let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some(name),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    })?;
    Ok(gpu.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some(name),
        layout: Some(&pipeline_layout),
        module: &module,
        entry_point: Some(entry_point),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
    })?)
}

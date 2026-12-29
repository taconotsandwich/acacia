//! The capture's pipelines, its cube and the image-based lighting it is
//! filtered and projected into, made once for a device.

use std::collections::BTreeSet;

use acacia_core::FilterMode;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, ComputePass,
    ComputePipeline, ComputePipelineDescriptor, PipelineCompilationOptions, PipelineLayoutDescriptor, Sampler,
    ShaderModuleDescriptor, Texture, TextureView,
};
use acacia_gpu::{GpuDevice, GpuError, TextureStore};
use acacia_light3d::{IblFilter, IblFilterTargets, IblPrefilteredEnv, PREFILTER_BASE_SIZE};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDescriptor, BufferUsages,
    Extent3d, SamplerBindingType, SamplerDescriptor, ShaderStages, StorageTextureAccess, TextureDescriptor,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureViewDescriptor, TextureViewDimension,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use super::clouds::CloudCapture;
use super::sh::{ShProjection, ShTarget};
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
    Black,
}

pub(super) struct CaptureGpu {
    atmosphere_layout: BindGroupLayout,
    atmosphere: ComputePipeline,
    cubemap_layout: BindGroupLayout,
    cubemap: ComputePipeline,
    black_layout: BindGroupLayout,
    black: ComputePipeline,
    /// The atmosphere's capture view.
    view: Buffer,
    cubemap_params: Buffer,
    tables_sampler: Sampler,
    cubemap_sampler: Sampler,
    /// The captured cube's six faces, stored into.
    faces: TextureView,
    clear_faces: TextureView,
    /// The captured cube, which the tests read before its filtering.
    #[cfg(test)]
    pub(super) cube: Texture,
    filter: IblFilter,
    targets: IblFilterTargets,
    pub(super) prefiltered: IblPrefilteredEnv,
    projection: ShProjection,
    pub(super) sh: ShTarget,
    pub(super) clear_sh: ShTarget,
    pub(super) clouds: CloudCapture,
}

impl CaptureGpu {
    /// The capture and the filtered lighting it produces.
    pub(super) fn new(gpu: &GpuDevice, library: &ShaderLibrary) -> Result<Self, ShaderError> {
        let atmosphere_layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                uniform_entry(0),
                uniform_entry(1),
                texture_entry(2, TextureViewDimension::D2),
                texture_entry(3, TextureViewDimension::D2),
                sampler_entry(4),
                faces_entry(5),
            ])
            .with_label("environment capture atmosphere"),
        )?;
        let cubemap_layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                uniform_entry(0),
                texture_entry(1, TextureViewDimension::Cube),
                sampler_entry(2),
                faces_entry(3),
            ])
            .with_label("environment capture cubemap"),
        )?;
        let black_layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![faces_entry(3)]).with_label("environment capture black"),
        )?;
        let tables_sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("environment capture tables".into()),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        let cubemap_sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("environment capture cubemap".into()),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        let cube = capture_texture(gpu, "environment capture")?;
        let clear = capture_texture(gpu, "cloud clear sky")?;
        let faces = capture_faces(&cube);
        let clear_faces = capture_faces(&clear);
        let cube_view = cube.create_view(&TextureViewDescriptor {
            label: Some("environment capture cube".into()),
            dimension: Some(TextureViewDimension::Cube),
            array_layer_count: Some(6),
            ..Default::default()
        });
        let prefiltered = IblPrefilteredEnv::new_empty(gpu)?;
        let filter = IblFilter::new(gpu, library)?;
        let targets = filter.targets(gpu, &cube_view, &prefiltered)?;
        let projection = ShProjection::new(gpu, library)?;
        let sh = projection.target(gpu, &cube)?;
        let clear_sh = projection.target(gpu, &clear)?;
        let clouds = CloudCapture::new(gpu, library, &clear_faces, &faces, &projection.nearest)?;
        let capture = Self {
            atmosphere: capture_pipeline(gpu, library, "sky_capture_atmosphere", "cs_main", &atmosphere_layout)?,
            atmosphere_layout,
            cubemap: capture_pipeline(gpu, library, "sky_capture_cubemap", "cs_main", &cubemap_layout)?,
            cubemap_layout,
            black: capture_pipeline(gpu, library, "sky_capture_cubemap", "cs_black", &black_layout)?,
            black_layout,
            view: uniform_buffer(gpu, "environment capture view", std::mem::size_of::<GpuSkyView>())?,
            cubemap_params: uniform_buffer(
                gpu,
                "environment capture cubemap",
                std::mem::size_of::<GpuCubemapCapture>(),
            )?,
            tables_sampler,
            cubemap_sampler,
            faces,
            clear_faces,
            #[cfg(test)]
            cube,
            filter,
            targets,
            prefiltered,
            sh,
            clear_sh,
            projection,
            clouds,
        };
        Ok(capture)
    }

    /// The group the atmosphere is captured from `tables` with.
    pub(super) fn atmosphere_group(
        &self,
        gpu: &GpuDevice,
        tables: &LutGpu,
        textures: &TextureStore,
        clouds: bool,
    ) -> Result<BindGroup, GpuError> {
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("environment capture atmosphere"),
            layout: &self.atmosphere_layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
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
                    resource: BindingResource::TextureView(self.target(clouds)),
                },
            ],
        })
    }

    /// The group a cubemap sky is captured from `source`, a cube view, with.
    pub(super) fn cubemap_group(
        &self,
        gpu: &GpuDevice,
        source: &TextureView,
        clouds: bool,
    ) -> Result<BindGroup, GpuError> {
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("environment capture cubemap"),
            layout: &self.cubemap_layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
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
                    resource: BindingResource::TextureView(self.target(clouds)),
                },
            ],
        })
    }

    fn target(&self, clouds: bool) -> &TextureView {
        if clouds { &self.clear_faces } else { &self.faces }
    }

    pub(super) fn black_group(&self, gpu: &GpuDevice, clouds: bool) -> Result<BindGroup, GpuError> {
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("environment capture black"),
            layout: &self.black_layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[BindGroupEntry {
                binding: 3,
                resource: BindingResource::TextureView(self.target(clouds)),
            }],
        })
    }

    /// Write the view the atmosphere is captured from next.
    pub(super) fn write_view(&self, gpu: &GpuDevice, view: &GpuSkyView) -> Result<(), GpuError> {
        gpu.write_buffer(&self.view, 0, bytemuck::bytes_of(view))?;
        Ok(())
    }

    /// Write how a cubemap sky is captured next.
    pub(super) fn write_cubemap(&self, gpu: &GpuDevice, params: &GpuCubemapCapture) -> Result<(), GpuError> {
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
        clouds: Option<&BindGroup>,
    ) {
        pass.set_pipeline(match kind {
            CaptureKind::Atmosphere => &self.atmosphere,
            CaptureKind::Cubemap => &self.cubemap,
            CaptureKind::Black => &self.black,
        });
        pass.set_bind_group(0, group, &[]);
        let groups = CAPTURE_SIZE.div_ceil(WORKGROUP_SIZE);
        pass.dispatch_workgroups(groups, groups, 6);
        if let Some(inputs) = clouds {
            self.projection.dispatch(pass, &self.clear_sh);
            self.clouds.dispatch(pass, inputs, groups);
        }
        self.filter.dispatch(pass, &self.targets);
        self.projection.dispatch(pass, &self.sh);
    }
}

fn capture_texture(gpu: &GpuDevice, label: &str) -> Result<Texture, GpuError> {
    gpu.create_texture(
        &TextureDescriptor::new(
            Extent3d {
                width: CAPTURE_SIZE,
                height: CAPTURE_SIZE,
                depth_or_array_layers: 6,
            },
            TextureDimension::D2,
            TextureFormat::Rgba16Float,
            TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
        )
        .with_label(label),
    )
}

fn capture_faces(cube: &Texture) -> TextureView {
    cube.create_view(&TextureViewDescriptor {
        label: Some("environment capture faces".into()),
        dimension: Some(TextureViewDimension::D2Array),
        array_layer_count: Some(6),
        ..Default::default()
    })
}

fn uniform_buffer(gpu: &GpuDevice, label: &str, size: usize) -> Result<Buffer, GpuError> {
    gpu.create_buffer(&BufferDescriptor::labeled(
        label,
        size as u64,
        BufferUsages::UNIFORM | BufferUsages::COPY_DST,
    ))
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

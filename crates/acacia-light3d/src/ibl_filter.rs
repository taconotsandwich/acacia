//! The filter that turns an environment cube into image-based lighting: the
//! prefiltered specular mips of an [`IblPrefilteredEnv`] and the diffuse
//! irradiance of an [`IblDiffuseIrradiance`].
//!
//! The pipelines and the uniforms of each mip are made once; the bind
//! groups for one source and its two targets are made once more
//! ([`IblFilter::targets`]); each filtering then only records dispatches into
//! a compute pass of the caller's ([`IblFilter::dispatch`]), so it runs in
//! the frame graph after whatever fills the source.

use std::collections::BTreeSet;

use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBindingType,
    BufferInitDescriptor, ComputePass, ComputePipeline, ComputePipelineDescriptor,
    PipelineCompilationOptions, PipelineLayoutDescriptor, Sampler, SamplerBindingType,
    ShaderModuleDescriptor, Texture, TextureView, TextureViewDescriptor,
};
use acacia_gpu::{
    AddressMode, BufferUsages, GpuDevice, GpuError, GpuFilterMode, MipmapFilterMode,
    SamplerDescriptor, ShaderStages, StorageTextureAccess, TextureFormat, TextureSampleType,
    TextureViewDimension,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use crate::{
    IblDiffuseIrradiance, IblPrefilteredEnv, IRRADIANCE_FACE_SIZE, PREFILTER_BASE_SIZE,
    PREFILTER_MIP_COUNT,
};

/// The texels across each side of the filters' workgroups.
const WORKGROUP_SIZE: u32 = 8;

/// One filter dispatch's uniforms. Matches `PrefilterParams` in
/// `shaders/ibl/prefilter_env.wgsl` and, without the roughness,
/// `IrradianceParams` in `shaders/ibl/irradiance.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FilterParams {
    /// The destination's texels across each face.
    face_size: f32,
    roughness: f32,
    _pad: [f32; 2],
}

/// The prefilter and irradiance pipelines and their uniforms, made once for
/// a device.
#[derive(Clone)]
pub struct IblFilter {
    layout: BindGroupLayout,
    prefilter: ComputePipeline,
    irradiance: ComputePipeline,
    /// Samples the source cube.
    sampler: Sampler,
    /// The prefilter's uniforms, mip by mip.
    prefilter_params: Vec<Buffer>,
    irradiance_params: Buffer,
}

/// The bind groups that filter one source cube into one pair of targets.
#[derive(Clone)]
pub struct IblFilterTargets {
    /// One per prefiltered mip.
    prefilter: Vec<BindGroup>,
    irradiance: BindGroup,
}

impl IblFilter {
    pub fn new(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Result<Self, ShaderError> {
        let layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("ibl_filter"),
            entries: &layout_entries(),
        })?;
        let sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("ibl_filter_source"),
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            address_mode_w: AddressMode::ClampToEdge,
            mag_filter: GpuFilterMode::Linear,
            min_filter: GpuFilterMode::Linear,
            mipmap_filter: MipmapFilterMode::Linear,
            ..Default::default()
        })?;
        let max_mip = (PREFILTER_MIP_COUNT - 1) as f32;
        let prefilter_params = (0..PREFILTER_MIP_COUNT)
            .map(|mip| {
                params_buffer(
                    gpu,
                    "ibl_prefilter_params",
                    prefilter_size(mip),
                    mip as f32 / max_mip,
                )
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            prefilter: pipeline(gpu, shaders, &layout, "ibl_prefilter_env")?,
            irradiance: pipeline(gpu, shaders, &layout, "ibl_irradiance")?,
            irradiance_params: params_buffer(
                gpu,
                "ibl_irradiance_params",
                IRRADIANCE_FACE_SIZE,
                0.0,
            )?,
            prefilter_params,
            layout,
            sampler,
        })
    }

    /// The bind groups that filter `source`, a cube view, into
    /// `prefiltered` and `irradiance`.
    pub fn targets(
        &self,
        gpu: &GpuDevice,
        source: &TextureView,
        prefiltered: &IblPrefilteredEnv,
        irradiance: &IblDiffuseIrradiance,
    ) -> Result<IblFilterTargets, GpuError> {
        let prefilter = self
            .prefilter_params
            .iter()
            .zip(0..)
            .map(|(params, mip)| {
                let target = face_layers(&prefiltered.texture, mip);
                self.group(gpu, source, &target, params)
            })
            .collect::<Result<_, _>>()?;
        let target = face_layers(&irradiance.texture, 0);
        Ok(IblFilterTargets {
            prefilter,
            irradiance: self.group(gpu, source, &target, &self.irradiance_params)?,
        })
    }

    /// Record the filtering of `targets`' source into its targets: every
    /// prefiltered mip, then the irradiance.
    pub fn dispatch(&self, pass: &mut ComputePass<'_>, targets: &IblFilterTargets) {
        pass.set_pipeline(&self.prefilter);
        for (group, mip) in targets.prefilter.iter().zip(0..) {
            pass.set_bind_group(0, group, &[]);
            let groups = prefilter_size(mip).div_ceil(WORKGROUP_SIZE);
            pass.dispatch_workgroups(groups, groups, 6);
        }
        pass.set_pipeline(&self.irradiance);
        pass.set_bind_group(0, &targets.irradiance, &[]);
        let groups = IRRADIANCE_FACE_SIZE.div_ceil(WORKGROUP_SIZE);
        pass.dispatch_workgroups(groups, groups, 6);
    }

    fn group(
        &self,
        gpu: &GpuDevice,
        source: &TextureView,
        target: &TextureView,
        params: &Buffer,
    ) -> Result<BindGroup, GpuError> {
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("ibl_filter"),
            layout: &self.layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(source),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&self.sampler),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(target),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: params.as_entire_binding(),
                },
            ],
        })
    }
}

/// The texels across each face of the prefiltered `mip`.
fn prefilter_size(mip: u32) -> u32 {
    (PREFILTER_BASE_SIZE >> mip).max(1)
}

fn params_buffer(
    gpu: &GpuDevice,
    label: &str,
    face_size: u32,
    roughness: f32,
) -> Result<Buffer, GpuError> {
    let params = FilterParams {
        face_size: face_size as f32,
        roughness,
        _pad: [0.0; 2],
    };
    gpu.create_buffer_init(&BufferInitDescriptor {
        label: Some(label),
        contents: bytemuck::bytes_of(&params),
        usage: BufferUsages::UNIFORM,
    })
}

/// The six faces of `mip` of a cube texture, one layer each, for a filter
/// to store into.
fn face_layers(texture: &Texture, mip: u32) -> TextureView {
    texture.create_view(&TextureViewDescriptor {
        label: Some("ibl_filter_target"),
        format: Some(TextureFormat::Rgba16Float),
        dimension: Some(TextureViewDimension::D2Array),
        base_mip_level: mip,
        mip_level_count: Some(1),
        base_array_layer: 0,
        array_layer_count: Some(6),
        ..Default::default()
    })
}

fn pipeline(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    layout: &BindGroupLayout,
    name: &str,
) -> Result<ComputePipeline, ShaderError> {
    let module = gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some(name),
        package: shaders.package(&VariantKey::new(name, BTreeSet::new()))?,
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
        entry_point: Some("cs_main"),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
    })?)
}

/// The source cube and its sampler, the six faces stored into, and the
/// dispatch's uniforms.
fn layout_entries() -> [BindGroupLayoutEntry; 4] {
    [
        BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Texture {
                sample_type: TextureSampleType::Float { filterable: true },
                view_dimension: TextureViewDimension::Cube,
                multisampled: false,
            },
            count: None,
        },
        BindGroupLayoutEntry {
            binding: 1,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Sampler(SamplerBindingType::Filtering),
            count: None,
        },
        BindGroupLayoutEntry {
            binding: 2,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::StorageTexture {
                access: StorageTextureAccess::WriteOnly,
                format: TextureFormat::Rgba16Float,
                view_dimension: TextureViewDimension::D2Array,
            },
            count: None,
        },
        BindGroupLayoutEntry {
            binding: 3,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        },
    ]
}

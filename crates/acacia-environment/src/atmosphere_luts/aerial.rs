//! Per-view atmosphere transport to finite distances along the camera rays.
use std::collections::BTreeSet;

use acacia_core::FilterMode;
use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, ComputePipeline, ComputePipelineDescriptor,
    PipelineLayoutDescriptor, Sampler, ShaderModuleDescriptor,
};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_material::CameraUniformBuffer;
use acacia_render::{EnvironmentEffects, ResourceSizing, camera::CurrentRenderCameraOutput, engine::RhiRenderGraph};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, SamplerDescriptor, ShaderStages,
    StorageTextureAccess, TextureViewDimension,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use super::AtmosphereLuts;
use super::gpu::{LUT_FORMAT, sampler_entry, table_entry, uniform_entry};

pub(crate) const LUMINANCE: &str = "atmosphere_aerial_luminance";
pub(crate) const TRANSMITTANCE: &str = "atmosphere_aerial_transmittance";
const SIDE: u32 = 32;

pub(super) struct AerialGpu {
    pipeline: ComputePipeline,
    layout: BindGroupLayout,
    sampler: Sampler,
}

impl AerialGpu {
    pub(super) fn new(gpu: &GpuDevice, library: &ShaderLibrary) -> Result<Self, ShaderError> {
        let storage = |binding| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::StorageTexture {
                access: StorageTextureAccess::WriteOnly,
                format: LUT_FORMAT,
                view_dimension: TextureViewDimension::D3,
            },
            count: None,
        };
        let mut entries = [
            uniform_entry(0),
            uniform_entry(1),
            uniform_entry(2),
            table_entry(3),
            table_entry(4),
            sampler_entry(5),
            storage(6),
            storage(7),
        ];
        for entry in &mut entries {
            entry.visibility = ShaderStages::COMPUTE;
        }
        let layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(entries.to_vec()).with_label("atmosphere aerial"),
        )?;
        let package = library.package(&VariantKey::new("sky_aerial_volume", BTreeSet::new()))?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("atmosphere aerial"),
            package,
        })?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("atmosphere aerial"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })?;
        let pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("atmosphere aerial"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("cs_main"),
            compilation_options: Default::default(),
            cache: None,
        })?;
        let sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("atmosphere aerial".into()),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        Ok(Self {
            pipeline,
            layout,
            sampler,
        })
    }
}

/// Build only when the view has both a valid atmosphere and camera. The
/// consumer schedules this before its draw, so these textures have a reader.
pub(super) fn build(graph: &mut RhiRenderGraph, world: &World, slices: u32) -> bool {
    if !(1..=128).contains(&slices) {
        return false;
    }
    if !world
        .get_resource::<CurrentRenderCameraOutput>()
        .is_some_and(|output| output.environment_effects.contains(EnvironmentEffects::FOG))
    {
        return false;
    }
    let Some(luts) = world.get_resource::<AtmosphereLuts>() else {
        return false;
    };
    if luts.view_scene.is_none() || luts.view.is_none() {
        return false;
    }
    let Some(lut) = luts.current_gpu() else {
        return false;
    };
    let Some(camera) = world.get_resource::<CameraUniformBuffer>().map(|camera| camera.buffer) else {
        return false;
    };
    luts.build_output_tables(graph);
    graph.add_compute_pass("atmosphere_aerial", |builder| {
        for table in [super::TRANSMITTANCE_LUT, super::MULTISCATTERING_LUT] {
            if builder.has_resource(table) {
                builder.read(table);
            }
        }
        let write_volume = |builder: &mut acacia_render::PassBuilder<'_>, name| {
            builder.write_volume(
                name,
                LUT_FORMAT,
                ResourceSizing::Fixed {
                    width: SIDE,
                    height: SIDE,
                },
                slices,
            )
        };
        let luminance_id = write_volume(builder, LUMINANCE);
        let transmittance_id = write_volume(builder, TRANSMITTANCE);
        builder.set_compute_execute(move |context, resources| {
            let mut execute = || -> Result<(), GpuError> {
                let volume = |id, name| {
                    resources
                        .allocations
                        .texture_handle(id)
                        .ok_or_else(|| GpuError::Command(format!("missing aerial volume {name}")))
                };
                let luminance = volume(luminance_id, LUMINANCE)?;
                let transmittance = volume(transmittance_id, TRANSMITTANCE)?;
                let group = resources.gpu.create_bind_group(&BindGroupDescriptor {
                    label: Some("atmosphere aerial"),
                    layout: &lut.aerial.layout,
                    lifetime: acacia_rhi::BindGroupLifetime::Transient,
                    entries: &[
                        BindGroupEntry {
                            binding: 0,
                            resource: lut.params.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: lut.view.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 2,
                            resource: resources.buffers.get(camera)?.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 3,
                            resource: BindingResource::TextureView(resources.textures.view(lut.transmittance)?),
                        },
                        BindGroupEntry {
                            binding: 4,
                            resource: BindingResource::TextureView(resources.textures.view(lut.multiscattering)?),
                        },
                        BindGroupEntry {
                            binding: 5,
                            resource: BindingResource::Sampler(&lut.aerial.sampler),
                        },
                        BindGroupEntry {
                            binding: 6,
                            resource: BindingResource::TextureView(resources.textures.view(luminance)?),
                        },
                        BindGroupEntry {
                            binding: 7,
                            resource: BindingResource::TextureView(resources.textures.view(transmittance)?),
                        },
                    ],
                })?;
                let pass = context.pass();
                pass.set_pipeline(&lut.aerial.pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.dispatch_workgroups(SIDE.div_ceil(4), SIDE.div_ceil(4), slices.div_ceil(4));
                Ok(())
            };
            if let Err(error) = execute() {
                tracing::error!("Atmosphere aerial volume failed: {error}");
            }
        });
    });
    true
}

use acacia_ecs::World;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::skybox::Skybox;
use acacia_render::RenderTargetSettings;
use acacia_render::{dispatch_indirect_draws, IndirectDrawBuffer, WgpuPassDispatcher};
use acacia_render::{IblBrdfLut, IblDiffuseIrradiance, IblPrefilteredEnv, PREFILTER_MIP_COUNT};

use crate::camera_uniforms::CameraUniformBuffer;
use crate::draw::DrawLists;
use crate::instance_gpu_buffer::InstanceGpuBuffer;
use crate::light_buffer::LightBuffer;
use crate::material::MaterialPassMask;
use crate::pbr::{DeferredLightingPipelineRes, PbrPipelineRes};
use crate::scene_color::{SceneColorTarget, SCENE_COLOR_READY};
use crate::shadow_feature::ShadowDepthPipelineRes;

/// GPU-side uniform for IBL parameters. Mirrors the WGSL `IblParams`
/// struct declared in `shaders/pbr/lighting.wgsl` under `HAS_IBL`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct IblParamsGpu {
    mip_max: f32,
    intensity: f32,
    _pad0: f32,
    _pad1: f32,
}

/// Deferred geometry pass writing albedo, normals, and metallic/roughness to
/// the gbuffer for later lighting.
pub struct GBufferFeature;

impl RenderFeature for GBufferFeature {
    fn id(&self) -> &'static str {
        "acacia::gbuffer"
    }

    fn name(&self) -> &str {
        "GBuffer"
    }

    fn description(&self) -> &str {
        "Deferred geometry pass writing albedo, normals, and metallic/roughness"
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("albedo".into()),
            PipelineSlot::Color("normal".into()),
            PipelineSlot::Color("metallic_roughness".into()),
            PipelineSlot::Color("emissive".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let depth_format = world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .unwrap_or_default()
            .depth_format;

        graph.add_pass("gbuffer", |b| {
            b.write_color("albedo", wgpu::TextureFormat::Rgba8Unorm);
            b.write_color("normal", wgpu::TextureFormat::Rgba16Float);
            b.write_color("metallic_roughness", wgpu::TextureFormat::Rg8Unorm);
            b.write_color("emissive", wgpu::TextureFormat::Rgba16Float);
            b.write_depth("depth", depth_format);
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(pipeline_res) = world.get_resource::<PbrPipelineRes>() else {
                    tracing::warn!("gbuffer: PbrPipelineRes missing");
                    return;
                };
                let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                    tracing::warn!("gbuffer: CameraUniformBuffer missing");
                    return;
                };
                let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                    tracing::warn!("gbuffer: DrawLists missing");
                    return;
                };
                let Some(instance_buffer) = world.get_resource::<InstanceGpuBuffer>() else {
                    tracing::warn!("gbuffer: InstanceGpuBuffer missing");
                    return;
                };
                let indirect_args = if res.gpu.supports_multi_draw_indirect() {
                    world
                        .get_resource::<IndirectDrawBuffer>()
                        .and_then(|indirect| indirect.gpu_buffer())
                        .and_then(|handle| res.buffers.get(handle).ok())
                } else {
                    None
                };

                let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                    tracing::warn!("gbuffer: camera bind group lookup failed");
                    return;
                };
                let Ok(instance_bg) = res.bind_groups.get_group(instance_buffer.bind_group) else {
                    tracing::warn!("gbuffer: instance bind group lookup failed");
                    return;
                };

                if draw_lists.gbuffer.is_empty() {
                    return;
                }

                let pass = ctx.wgpu_pass();
                pass.set_bind_group(0, camera_bg, &[]);
                pass.set_bind_group(1, &pipeline_res.empty_bg, &[]);
                pass.set_bind_group(4, instance_bg, &[]);

                // Track the active pipeline so we only rebind on a crossfade
                // boundary. When `crossfade_count == 0` (the common case) only
                // the base pipeline is ever bound.
                let mut current_pipeline: Option<*const wgpu::RenderPipeline> = None;
                for cmd in &draw_lists.gbuffer {
                    if !cmd.material_passes.contains(MaterialPassMask::GBUFFER) {
                        continue;
                    }

                    let target_pipeline =
                        pipeline_res.opaque_pipeline(cmd.crossfade, cmd.double_sided);
                    let target_ptr = target_pipeline as *const wgpu::RenderPipeline;
                    if current_pipeline != Some(target_ptr) {
                        pass.set_pipeline(target_pipeline);
                        current_pipeline = Some(target_ptr);
                    }

                    let Ok(model_bg) = res.bind_groups.get_group(cmd.model_bind_group) else {
                        continue;
                    };
                    pass.set_bind_group(2, model_bg, &[]);

                    let Some(material_bind_group) =
                        cmd.material_bind_group_for(MaterialPassMask::GBUFFER)
                    else {
                        continue;
                    };
                    let Ok(mat_bg) = res.bind_groups.get_group(material_bind_group) else {
                        continue;
                    };
                    pass.set_bind_group(3, mat_bg, &[]);

                    let vertex_buffer = cmd.vertex_buffer();
                    let Ok(vb) = res.buffers.get(vertex_buffer) else {
                        continue;
                    };
                    pass.set_vertex_buffer(0, vb.slice(..));

                    let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
                        continue;
                    };
                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);

                    if let (Some(indirect_buffer), Some(offset)) =
                        (indirect_args, cmd.indirect_args_offset)
                    {
                        let mut dispatcher = WgpuPassDispatcher::new(pass, indirect_buffer);
                        dispatch_indirect_draws(
                            &mut dispatcher,
                            res.gpu.supports_multi_draw_indirect(),
                            offset,
                            1,
                        );
                    } else {
                        pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, 0..1);
                    }
                }
            });
        });
    }
}

/// Fullscreen deferred lighting pass with Cook-Torrance BRDF. Reads the
/// gbuffer textures and produces an HDR color output.
pub struct DeferredLightingFeature;

impl RenderFeature for DeferredLightingFeature {
    fn id(&self) -> &'static str {
        "acacia::deferred_lighting"
    }

    fn name(&self) -> &str {
        "Deferred Lighting"
    }

    fn description(&self) -> &str {
        "Fullscreen deferred lighting pass with Cook-Torrance BRDF"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("albedo".into()),
            PipelineSlot::Color("normal".into()),
            PipelineSlot::Color("metallic_roughness".into()),
            PipelineSlot::Color("emissive".into()),
            PipelineSlot::Buffer("light_buffer".into()),
            // Optional: PipelineSlot::Color("ao_blurred") -- from SSAO
            // Optional: PipelineSlot::Color("volumetric_result") -- from Volumetrics
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let hdr_format = world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .unwrap_or_default()
            .hdr_format;

        graph.add_pass("deferred_lighting", |b| {
            b.read("albedo");
            b.read("normal");
            b.read("metallic_roughness");
            b.read("emissive");

            // Optional: SSAO ambient occlusion
            let has_ssao = b.has_resource("ao_blurred");
            if has_ssao {
                b.read("ao_blurred");
            }

            // Optional: Volumetric lighting
            let has_volumetrics = b.has_resource("volumetric_result");
            if has_volumetrics {
                b.read("volumetric_result");
            }

            // Optional: Shadow atlas (2D: locals + fallback cascades)
            let has_shadow_atlas = b.has_resource("shadow_atlas");
            if has_shadow_atlas {
                b.read("shadow_atlas");
            }

            // Optional: directional cascade depth array (multiview path). Reading
            // it gives the array TEXTURE_BINDING usage and orders this pass after
            // the multiview cascade pass.
            let has_shadow_cascades = b.has_resource("shadow_cascades");
            if has_shadow_cascades {
                b.read("shadow_cascades");
            }

            // Optional: point-light depth cube-array (multiview path). Reading it
            // gives the array TEXTURE_BINDING usage and orders this pass after the
            // per-light cube passes.
            let has_shadow_point_cubes = b.has_resource("shadow_point_cubes");
            if has_shadow_point_cubes {
                b.read("shadow_point_cubes");
            }

            // Optional: spot-light depth 2D-array (multiview path). Reading it
            // gives the array TEXTURE_BINDING usage and orders this pass after the
            // windowed spot passes.
            let has_shadow_spot_array = b.has_resource("shadow_spot_array");
            if has_shadow_spot_array {
                b.read("shadow_spot_array");
            }

            b.write_color("hdr", hdr_format);
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(pipeline_res) = world.get_resource::<DeferredLightingPipelineRes>() else {
                    tracing::warn!("deferred_lighting: DeferredLightingPipelineRes missing");
                    return;
                };
                let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                    tracing::warn!("deferred_lighting: CameraUniformBuffer missing");
                    return;
                };
                let Some(light_buffer) = world.get_resource::<LightBuffer>() else {
                    tracing::warn!("deferred_lighting: LightBuffer missing");
                    return;
                };

                let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                    return;
                };
                let Ok(light_bg) = res.bind_groups.get_group(light_buffer.bind_group) else {
                    return;
                };

                let Some(&albedo_id) = res.resource_names.get("albedo") else {
                    return;
                };
                let Some(&normal_id) = res.resource_names.get("normal") else {
                    return;
                };
                let Some(&mr_id) = res.resource_names.get("metallic_roughness") else {
                    return;
                };
                let Some(&emissive_id) = res.resource_names.get("emissive") else {
                    return;
                };

                let Some(albedo_handle) = res.allocations.texture_handle(albedo_id) else {
                    return;
                };
                let Some(normal_handle) = res.allocations.texture_handle(normal_id) else {
                    return;
                };
                let Some(mr_handle) = res.allocations.texture_handle(mr_id) else {
                    return;
                };
                let Some(emissive_handle) = res.allocations.texture_handle(emissive_id) else {
                    return;
                };

                let Ok(albedo_view) = res.textures.view(albedo_handle) else {
                    return;
                };
                let Ok(normal_view) = res.textures.view(normal_handle) else {
                    return;
                };
                let Ok(mr_view) = res.textures.view(mr_handle) else {
                    return;
                };
                let Ok(emissive_view) = res.textures.view(emissive_handle) else {
                    return;
                };

                // Resolve shadow atlas texture view only when this graph pass
                // declared a shadow read. The no-shadow pipeline has no group 3.
                let shadow_atlas_view = if has_shadow_atlas {
                    let view = res
                        .resource_names
                        .get("shadow_atlas")
                        .and_then(|&id| res.allocations.texture_handle(id))
                        .and_then(|handle| res.textures.view(handle).ok());
                    if view.is_none() {
                        tracing::warn!(
                            "deferred_lighting: shadow atlas unavailable; falling back to no-shadow pipeline"
                        );
                    }
                    view
                } else {
                    None
                };

                // Resolve the directional cascade depth array (multiview path).
                // Build an explicit `D2Array` view: wgpu's *default* view of a
                // texture is `D2` when it has a single array layer (the gate's
                // 1-cascade case), which would not satisfy the `D2Array` binding.
                let shadow_cascades_view = if has_shadow_cascades {
                    res.resource_names
                        .get("shadow_cascades")
                        .and_then(|&id| res.allocations.texture_handle(id))
                        .and_then(|handle| res.textures.texture(handle).ok())
                        .map(|texture| {
                            texture.create_view(&wgpu::TextureViewDescriptor {
                                label: Some("shadow_cascades_array_view"),
                                dimension: Some(wgpu::TextureViewDimension::D2Array),
                                ..Default::default()
                            })
                        })
                } else {
                    None
                };

                // Resolve the point-light cube-array (multiview path) as an
                // explicit `CubeArray` sample view of the same `shadow_point_cubes`
                // texture the per-light windowed passes rendered (which used
                // `D2Array` render views of the same layers).
                let shadow_point_cubes_view = if has_shadow_point_cubes {
                    res.resource_names
                        .get("shadow_point_cubes")
                        .and_then(|&id| res.allocations.texture_handle(id))
                        .and_then(|handle| res.textures.texture(handle).ok())
                        .map(|texture| {
                            texture.create_view(&wgpu::TextureViewDescriptor {
                                label: Some("shadow_point_cubes_cube_array_view"),
                                dimension: Some(wgpu::TextureViewDimension::CubeArray),
                                ..Default::default()
                            })
                        })
                } else {
                    None
                };

                // Resolve the spot-light depth 2D-array (multiview path). Build an
                // explicit `D2Array` view of the same `shadow_spot_array` texture
                // the windowed spot passes rendered (they used `D2Array` render
                // views over disjoint layer windows of this texture).
                let shadow_spot_array_view = if has_shadow_spot_array {
                    res.resource_names
                        .get("shadow_spot_array")
                        .and_then(|&id| res.allocations.texture_handle(id))
                        .and_then(|handle| res.textures.texture(handle).ok())
                        .map(|texture| {
                            texture.create_view(&wgpu::TextureViewDescriptor {
                                label: Some("shadow_spot_array_view"),
                                dimension: Some(wgpu::TextureViewDimension::D2Array),
                                ..Default::default()
                            })
                        })
                } else {
                    None
                };

                let sampler = res.gpu.device().create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("gbuffer_sampler"),
                    mag_filter: wgpu::FilterMode::Nearest,
                    min_filter: wgpu::FilterMode::Nearest,
                    ..Default::default()
                });

                let gbuffer_bg = res
                    .gpu
                    .device()
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("gbuffer_textures"),
                        layout: &pipeline_res.gbuffer_bg_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(albedo_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(normal_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::TextureView(mr_view),
                            },
                            // binding 3: emissive (alpha packs NDC depth for world pos reconstruction)
                            wgpu::BindGroupEntry {
                                binding: 3,
                                resource: wgpu::BindingResource::TextureView(emissive_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 4,
                                resource: wgpu::BindingResource::Sampler(&sampler),
                            },
                        ],
                    });

                // A guaranteed 1-layer `D2Array` depth view used for binding 3
                // when no real cascade array exists (fallback path), so the
                // single lit pipeline's layout is always satisfied. The shader
                // never samples it because `use_cascade_array` is 0 there.
                let dummy_cascade_array = if shadow_cascades_view.is_none() {
                    let texture = res.gpu.device().create_texture(&wgpu::TextureDescriptor {
                        label: Some("shadow_cascades_dummy"),
                        size: wgpu::Extent3d {
                            width: 1,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Depth32Float,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    });
                    let view = texture.create_view(&wgpu::TextureViewDescriptor {
                        label: Some("shadow_cascades_dummy_view"),
                        dimension: Some(wgpu::TextureViewDimension::D2Array),
                        array_layer_count: Some(1),
                        ..Default::default()
                    });
                    Some(view)
                } else {
                    None
                };

                // A guaranteed 6-layer (one cube) 1x1 `CubeArray` depth view used
                // for binding 4 when no real point-cube array exists (fallback
                // path), so the single lit pipeline's layout is always satisfied.
                // The shader never samples it because `use_point_cube_array` is 0
                // there.
                let dummy_point_cube_array = if shadow_point_cubes_view.is_none() {
                    let texture = res.gpu.device().create_texture(&wgpu::TextureDescriptor {
                        label: Some("shadow_point_cubes_dummy"),
                        size: wgpu::Extent3d {
                            width: 1,
                            height: 1,
                            depth_or_array_layers: 6,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Depth32Float,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    });
                    let view = texture.create_view(&wgpu::TextureViewDescriptor {
                        label: Some("shadow_point_cubes_dummy_view"),
                        dimension: Some(wgpu::TextureViewDimension::CubeArray),
                        array_layer_count: Some(6),
                        ..Default::default()
                    });
                    Some(view)
                } else {
                    None
                };

                // A guaranteed 1-layer 1x1 `D2Array` depth view used for binding 5
                // when no real spot array exists (fallback path), so the single lit
                // pipeline's layout is always satisfied. The shader never samples
                // it because `use_spot_array` is 0 there.
                let dummy_spot_array = if shadow_spot_array_view.is_none() {
                    let texture = res.gpu.device().create_texture(&wgpu::TextureDescriptor {
                        label: Some("shadow_spot_array_dummy"),
                        size: wgpu::Extent3d {
                            width: 1,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Depth32Float,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    });
                    let view = texture.create_view(&wgpu::TextureViewDescriptor {
                        label: Some("shadow_spot_array_dummy_view"),
                        dimension: Some(wgpu::TextureViewDimension::D2Array),
                        array_layer_count: Some(1),
                        ..Default::default()
                    });
                    Some(view)
                } else {
                    None
                };

                let shadow_bg = shadow_atlas_view.and_then(|atlas_view| {
                    let Some(shadow_bg_layout) = pipeline_res.shadow_bg_layout.as_ref() else {
                        // Device lacks cube-array / comparison-sampler support
                        // (e.g. iOS Simulator); the shadow lighting variants were
                        // never built, so render without point-light shadows.
                        return None;
                    };

                    let Some(shadow_pipeline) = world.get_resource::<ShadowDepthPipelineRes>()
                    else {
                        tracing::warn!(
                            "deferred_lighting: shadow atlas present but ShadowDepthPipelineRes missing; falling back to no-shadow pipeline"
                        );
                        return None;
                    };

                    let Ok(shadow_ub) = res.buffers.get(shadow_pipeline.shadow_uniform_buffer)
                    else {
                        tracing::warn!(
                            "deferred_lighting: shadow uniform buffer unavailable; falling back to no-shadow pipeline"
                        );
                        return None;
                    };

                    let cascade_array_view = shadow_cascades_view
                        .as_ref()
                        .or(dummy_cascade_array.as_ref())
                        .expect("cascade array view: real or dummy is always present");

                    let point_cube_array_view = shadow_point_cubes_view
                        .as_ref()
                        .or(dummy_point_cube_array.as_ref())
                        .expect("point cube array view: real or dummy is always present");

                    let spot_array_view = shadow_spot_array_view
                        .as_ref()
                        .or(dummy_spot_array.as_ref())
                        .expect("spot array view: real or dummy is always present");

                    let shadow_sampler =
                        res.gpu.device().create_sampler(&wgpu::SamplerDescriptor {
                            label: Some("shadow_comparison_sampler"),
                            compare: Some(wgpu::CompareFunction::LessEqual),
                            mag_filter: wgpu::FilterMode::Linear,
                            min_filter: wgpu::FilterMode::Linear,
                            ..Default::default()
                        });

                    Some(
                        res.gpu
                            .device()
                            .create_bind_group(&wgpu::BindGroupDescriptor {
                                label: Some("shadow_data"),
                                layout: shadow_bg_layout,
                                entries: &[
                                    wgpu::BindGroupEntry {
                                        binding: 0,
                                        resource: wgpu::BindingResource::TextureView(atlas_view),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 1,
                                        resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 2,
                                        resource: shadow_ub.as_entire_binding(),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 3,
                                        resource: wgpu::BindingResource::TextureView(
                                            cascade_array_view,
                                        ),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 4,
                                        resource: wgpu::BindingResource::TextureView(
                                            point_cube_array_view,
                                        ),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 5,
                                        resource: wgpu::BindingResource::TextureView(
                                            spot_array_view,
                                        ),
                                    },
                                ],
                            }),
                    )
                });

                // Build the IBL bind group when the prefiltered env cube,
                // the BRDF LUT, and the diffuse irradiance cube are all
                // present. Any one missing falls back to the non-IBL
                // pipeline (flat 0.03 ambient), so partial-setup worlds
                // still render.
                let ibl_bg = world.get_resource::<IblPrefilteredEnv>().and_then(|env| {
                    let brdf = world.get_resource::<IblBrdfLut>()?;
                    let irradiance = world.get_resource::<IblDiffuseIrradiance>()?;
                    let intensity = world
                        .get_resource::<Skybox>()
                        .map(|s| s.intensity)
                        .unwrap_or(1.0);
                    let params = IblParamsGpu {
                        mip_max: (PREFILTER_MIP_COUNT - 1) as f32,
                        intensity,
                        _pad0: 0.0,
                        _pad1: 0.0,
                    };
                    let params_buf =
                        res.gpu.device().create_buffer(&wgpu::BufferDescriptor {
                            label: Some("ibl_params"),
                            size: std::mem::size_of::<IblParamsGpu>() as u64,
                            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                            mapped_at_creation: false,
                        });
                    res.gpu
                        .queue()
                        .write_buffer(&params_buf, 0, bytemuck::bytes_of(&params));

                    Some(
                        res.gpu
                            .device()
                            .create_bind_group(&wgpu::BindGroupDescriptor {
                                label: Some("ibl_bg"),
                                layout: &pipeline_res.ibl_bg_layout,
                                entries: &[
                                    wgpu::BindGroupEntry {
                                        binding: 0,
                                        resource: wgpu::BindingResource::TextureView(&env.view),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 1,
                                        resource: wgpu::BindingResource::Sampler(&env.sampler),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 2,
                                        resource: wgpu::BindingResource::TextureView(&brdf.view),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 3,
                                        resource: wgpu::BindingResource::Sampler(&brdf.sampler),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 4,
                                        resource: params_buf.as_entire_binding(),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 5,
                                        resource: wgpu::BindingResource::TextureView(
                                            &irradiance.view,
                                        ),
                                    },
                                    wgpu::BindGroupEntry {
                                        binding: 6,
                                        resource: wgpu::BindingResource::Sampler(
                                            &irradiance.sampler,
                                        ),
                                    },
                                ],
                            }),
                    )
                });

                // `shadow_bg` is only `Some` when `shadow_bg_layout` exists,
                // which is the same gate that builds the shadow pipelines, so
                // the `unwrap_or` fallbacks are belt-and-suspenders for
                // capability-limited devices and never taken on capable ones.
                let pipeline = match (shadow_bg.is_some(), ibl_bg.is_some()) {
                    (true, true) => pipeline_res
                        .shadow_ibl_pipeline
                        .as_ref()
                        .unwrap_or(&pipeline_res.ibl_pipeline),
                    (true, false) => pipeline_res
                        .shadow_pipeline
                        .as_ref()
                        .unwrap_or(&pipeline_res.pipeline),
                    (false, true) => &pipeline_res.ibl_pipeline,
                    (false, false) => &pipeline_res.pipeline,
                };

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &gbuffer_bg, &[]);
                pass.set_bind_group(1, camera_bg, &[]);
                pass.set_bind_group(2, light_bg, &[]);
                if let Some(shadow_bg) = shadow_bg.as_ref() {
                    pass.set_bind_group(3, shadow_bg, &[]);
                } else if ibl_bg.is_some() {
                    // Fill the empty slot reserved by the IBL pipeline
                    // layout so wgpu's bind-group-coverage check passes.
                    pass.set_bind_group(3, &pipeline_res.empty_bg, &[]);
                }
                if let Some(ibl_bg) = ibl_bg.as_ref() {
                    pass.set_bind_group(4, &pipeline_res.empty_bg, &[]);
                    pass.set_bind_group(5, &pipeline_res.empty_bg, &[]);
                    pass.set_bind_group(6, ibl_bg, &[]);
                }

                pass.draw(0..3, 0..1);
            });
        });
    }
}

/// Forward-extended opaque PBR pass. Draws opaque metallic-roughness materials
/// that declare one or more shading-extension lobes (clearcoat, sheen,
/// transmission, specular, anisotropy). Registered after `DeferredLightingFeature`
/// so its output composites over the deferred lighting result in `hdr`; it reads
/// the G-buffer `depth` (loaded, then stored) so its depth-tested, depth-writing
/// draws interleave correctly with the deferred geometry and the later skybox /
/// transparent passes.
///
/// Plain metallic-roughness PBR never reaches this pass: only materials whose
/// pass mask carries `FORWARD_PBR` are collected into `DrawLists::forward_pbr`.
/// Because that list is separate from `unlit`/`lit`, extension-flagged draws are
/// also excluded from the GPU-driven bindless batches by construction.
pub struct ForwardOpaquePbrFeature;

impl RenderFeature for ForwardOpaquePbrFeature {
    fn id(&self) -> &'static str {
        "acacia::forward_opaque_pbr"
    }

    fn name(&self) -> &str {
        "Forward Opaque PBR"
    }

    fn description(&self) -> &str {
        "Forward-extended opaque pass for PBR materials with shading lobes"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let target_settings = world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .unwrap_or_default();
        let hdr_format = target_settings.hdr_format;

        graph.add_pass("forward_opaque_pbr", |b| {
            b.write_color("hdr", hdr_format);
            // Read (not write) depth: the G-buffer already produced it and
            // `DeferredLightingFeature` still has a read edge on it, so becoming
            // a second graph-level writer would form a 1->2->1 cycle. A read
            // edge still yields a writable depth attachment (LoadOp::Load +
            // StoreOp::Store), so the forward-opaque pipeline's depth_write draws
            // depth-test against the deferred geometry and record their own depth.
            b.read_depth("depth");
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(pipeline_res) = world.get_resource::<PbrPipelineRes>() else {
                    tracing::warn!("forward_opaque_pbr: PbrPipelineRes missing");
                    return;
                };
                let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                    tracing::warn!("forward_opaque_pbr: CameraUniformBuffer missing");
                    return;
                };
                let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                    tracing::warn!("forward_opaque_pbr: DrawLists missing");
                    return;
                };
                if draw_lists.forward_pbr.is_empty() {
                    return;
                }
                let Some(light_buffer) = world.get_resource::<LightBuffer>() else {
                    tracing::warn!("forward_opaque_pbr: LightBuffer missing");
                    return;
                };
                let Some(instance_buffer) = world.get_resource::<InstanceGpuBuffer>() else {
                    tracing::warn!("forward_opaque_pbr: InstanceGpuBuffer missing");
                    return;
                };
                let indirect_args = if res.gpu.supports_multi_draw_indirect() {
                    world
                        .get_resource::<IndirectDrawBuffer>()
                        .and_then(|indirect| indirect.gpu_buffer())
                        .and_then(|handle| res.buffers.get(handle).ok())
                } else {
                    None
                };

                let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                    tracing::warn!("forward_opaque_pbr: camera bind group lookup failed");
                    return;
                };
                let Ok(light_bg) = res.bind_groups.get_group(light_buffer.bind_group) else {
                    tracing::warn!("forward_opaque_pbr: light bind group lookup failed");
                    return;
                };
                let Ok(instance_bg) = res.bind_groups.get_group(instance_buffer.bind_group) else {
                    tracing::warn!("forward_opaque_pbr: instance bind group lookup failed");
                    return;
                };

                let pass = ctx.wgpu_pass();
                // Forward (lit) layout: camera at 0, lights at 1, instances at 4
                // are constant across the whole list; model (2) and material (3)
                // vary per draw.
                pass.set_bind_group(0, camera_bg, &[]);
                pass.set_bind_group(1, light_bg, &[]);
                pass.set_bind_group(4, instance_bg, &[]);

                // Opaque draws render front-to-back order-independently, so no
                // reversal (unlike the transparent pass). Rebind the pipeline
                // only across a crossfade / cull-mode boundary.
                let mut current_pipeline: Option<*const wgpu::RenderPipeline> = None;
                for cmd in &draw_lists.forward_pbr {
                    if !cmd.material_passes.contains(MaterialPassMask::FORWARD_PBR) {
                        continue;
                    }

                    let target_pipeline =
                        pipeline_res.forward_opaque_pipeline(cmd.crossfade, cmd.double_sided);
                    let target_ptr = target_pipeline as *const wgpu::RenderPipeline;
                    if current_pipeline != Some(target_ptr) {
                        pass.set_pipeline(target_pipeline);
                        current_pipeline = Some(target_ptr);
                    }

                    let Ok(model_bg) = res.bind_groups.get_group(cmd.model_bind_group) else {
                        continue;
                    };
                    pass.set_bind_group(2, model_bg, &[]);

                    let Some(material_bind_group) =
                        cmd.material_bind_group_for(MaterialPassMask::FORWARD_PBR)
                    else {
                        continue;
                    };
                    let Ok(mat_bg) = res.bind_groups.get_group(material_bind_group) else {
                        continue;
                    };
                    pass.set_bind_group(3, mat_bg, &[]);

                    let vertex_buffer = cmd.vertex_buffer();
                    let Ok(vb) = res.buffers.get(vertex_buffer) else {
                        continue;
                    };
                    pass.set_vertex_buffer(0, vb.slice(..));

                    let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
                        continue;
                    };
                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);

                    if let (Some(indirect_buffer), Some(offset)) =
                        (indirect_args, cmd.indirect_args_offset)
                    {
                        let mut dispatcher = WgpuPassDispatcher::new(pass, indirect_buffer);
                        dispatch_indirect_draws(
                            &mut dispatcher,
                            res.gpu.supports_multi_draw_indirect(),
                            offset,
                            1,
                        );
                    } else {
                        pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, 0..1);
                    }
                }
            });
        });
    }
}

/// Forward transmissive PBR pass (KHR_materials_transmission / _volume /
/// _ior). Draws opaque PBR materials whose transmission lobe is active, after
/// the `scene_color_copy` pass has snapshotted the opaque scene, so their
/// fragment shader (`fs_transmissive`) can sample what lies behind the glass.
///
/// Transmission is NOT alpha blending: these draws keep opaque depth
/// semantics (depth-test + depth-write on, no blend state) and are collected
/// into their own `DrawLists::transmissive` list, never the transparent one.
/// Ordering is edge-driven: the `scene_color_ready` buffer read places this
/// pass after the snapshot, and the `hdr` write appends it to the writer
/// chain after the skybox (the snapshot's source), before the transparent
/// pass.
pub struct ForwardTransmissiveFeature;

impl RenderFeature for ForwardTransmissiveFeature {
    fn id(&self) -> &'static str {
        "acacia::forward_transmissive"
    }

    fn name(&self) -> &str {
        "Forward Transmissive"
    }

    fn description(&self) -> &str {
        "Forward pass for transmissive PBR materials sampling the scene-color snapshot"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Depth("depth".into()),
            PipelineSlot::Buffer(SCENE_COLOR_READY.into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let target_settings = world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .unwrap_or_default();
        let hdr_format = target_settings.hdr_format;

        graph.add_pass("forward_transmissive", |b| {
            b.write_color("hdr", hdr_format);
            // Same read-not-write depth reasoning as forward_opaque_pbr: the
            // read edge yields a writable depth attachment (LoadOp::Load +
            // StoreOp::Store) without forming a second-writer cycle, so the
            // transmissive pipeline's depth_write draws test against all
            // opaque geometry and record their own depth for later passes.
            b.read_depth("depth");
            // Ordering token from scene_color_copy: guarantees the snapshot
            // of the pre-transmissive hdr is complete before this pass
            // overwrites hdr.
            b.read_buffer(SCENE_COLOR_READY);
            b.set_execute_with_world(move |ctx, world, res| {
                let Some(pipeline_res) = world.get_resource::<PbrPipelineRes>() else {
                    tracing::warn!("forward_transmissive: PbrPipelineRes missing");
                    return;
                };
                let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                    tracing::warn!("forward_transmissive: CameraUniformBuffer missing");
                    return;
                };
                let Some(draw_lists) = world.get_resource::<DrawLists>() else {
                    tracing::warn!("forward_transmissive: DrawLists missing");
                    return;
                };
                if draw_lists.transmissive.is_empty() {
                    return;
                }
                let Some(scene_color) = world.get_resource::<SceneColorTarget>() else {
                    tracing::warn!("forward_transmissive: SceneColorTarget missing");
                    return;
                };
                let Some(light_buffer) = world.get_resource::<LightBuffer>() else {
                    tracing::warn!("forward_transmissive: LightBuffer missing");
                    return;
                };
                let Some(instance_buffer) = world.get_resource::<InstanceGpuBuffer>() else {
                    tracing::warn!("forward_transmissive: InstanceGpuBuffer missing");
                    return;
                };
                let indirect_args = if res.gpu.supports_multi_draw_indirect() {
                    world
                        .get_resource::<IndirectDrawBuffer>()
                        .and_then(|indirect| indirect.gpu_buffer())
                        .and_then(|handle| res.buffers.get(handle).ok())
                } else {
                    None
                };

                let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                    tracing::warn!("forward_transmissive: camera bind group lookup failed");
                    return;
                };
                let Ok(light_bg) = res.bind_groups.get_group(light_buffer.bind_group) else {
                    tracing::warn!("forward_transmissive: light bind group lookup failed");
                    return;
                };
                let Ok(instance_bg) = res.bind_groups.get_group(instance_buffer.bind_group) else {
                    tracing::warn!("forward_transmissive: instance bind group lookup failed");
                    return;
                };

                let pass = ctx.wgpu_pass();
                // Transmissive layout: the forward (lit) groups plus the
                // scene-color snapshot at 5. Camera (0), lights (1), instances
                // (4), and the snapshot (5) are constant across the list;
                // model (2) and material (3) vary per draw.
                pass.set_bind_group(0, camera_bg, &[]);
                pass.set_bind_group(1, light_bg, &[]);
                pass.set_bind_group(4, instance_bg, &[]);
                pass.set_bind_group(5, &scene_color.fragment_bind_group, &[]);

                // Opaque depth semantics render order-independently (no
                // back-to-front reversal). Rebind the pipeline only across a
                // crossfade / cull-mode boundary.
                let mut current_pipeline: Option<*const wgpu::RenderPipeline> = None;
                for cmd in &draw_lists.transmissive {
                    if !cmd
                        .material_passes
                        .contains(MaterialPassMask::FORWARD_TRANSMISSIVE)
                    {
                        continue;
                    }

                    let target_pipeline =
                        pipeline_res.forward_transmissive_pipeline(cmd.crossfade, cmd.double_sided);
                    let target_ptr = target_pipeline as *const wgpu::RenderPipeline;
                    if current_pipeline != Some(target_ptr) {
                        pass.set_pipeline(target_pipeline);
                        current_pipeline = Some(target_ptr);
                    }

                    let Ok(model_bg) = res.bind_groups.get_group(cmd.model_bind_group) else {
                        continue;
                    };
                    pass.set_bind_group(2, model_bg, &[]);

                    let Some(material_bind_group) =
                        cmd.material_bind_group_for(MaterialPassMask::FORWARD_TRANSMISSIVE)
                    else {
                        continue;
                    };
                    let Ok(mat_bg) = res.bind_groups.get_group(material_bind_group) else {
                        continue;
                    };
                    pass.set_bind_group(3, mat_bg, &[]);

                    let vertex_buffer = cmd.vertex_buffer();
                    let Ok(vb) = res.buffers.get(vertex_buffer) else {
                        continue;
                    };
                    pass.set_vertex_buffer(0, vb.slice(..));

                    let Ok(ib) = res.buffers.get(cmd.gpu_mesh.index_buffer) else {
                        continue;
                    };
                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);

                    if let (Some(indirect_buffer), Some(offset)) =
                        (indirect_args, cmd.indirect_args_offset)
                    {
                        let mut dispatcher = WgpuPassDispatcher::new(pass, indirect_buffer);
                        dispatch_indirect_draws(
                            &mut dispatcher,
                            res.gpu.supports_multi_draw_indirect(),
                            offset,
                            1,
                        );
                    } else {
                        pass.draw_indexed(0..cmd.gpu_mesh.index_count, 0, 0..1);
                    }
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_gpu::TextureHandle;
    use acacia_render::debug::compiled_pass_names;

    use crate::features::{CompositeFeature, TonemapFeature};

    #[test]
    fn gbuffer_feature_produces_slots() {
        let feature = GBufferFeature;
        let produces = feature.produces();
        assert!(produces.contains(&PipelineSlot::Color("albedo".into())));
        assert!(produces.contains(&PipelineSlot::Color("normal".into())));
        assert!(produces.contains(&PipelineSlot::Color("metallic_roughness".into())));
        assert!(produces.contains(&PipelineSlot::Color("emissive".into())));
        assert!(produces.contains(&PipelineSlot::Depth("depth".into())));
        assert!(!produces.contains(&PipelineSlot::Buffer("light_buffer".into())));
    }

    #[test]
    fn deferred_lighting_requires_gbuffer() {
        let feature = DeferredLightingFeature;
        let requires = feature.requires();
        assert!(requires.contains(&PipelineSlot::Color("albedo".into())));
        assert!(requires.contains(&PipelineSlot::Color("normal".into())));
        assert!(requires.contains(&PipelineSlot::Color("metallic_roughness".into())));
        assert!(requires.contains(&PipelineSlot::Color("emissive".into())));
        assert!(requires.contains(&PipelineSlot::Buffer("light_buffer".into())));
    }

    #[test]
    fn deferred_lighting_produces_hdr() {
        let feature = DeferredLightingFeature;
        let produces = feature.produces();
        assert_eq!(produces.len(), 1);
        assert!(produces.contains(&PipelineSlot::Color("hdr".into())));
    }

    #[test]
    fn pipeline_validates_with_pbr_features() {
        let mut pipeline = acacia_render::RenderPipeline::new();
        pipeline.add_feature(Box::new(GBufferFeature));
        pipeline.add_feature(Box::new(DeferredLightingFeature));
        pipeline.add_feature(Box::new(TonemapFeature::new()));
        pipeline.add_feature(Box::new(CompositeFeature));
        assert!(pipeline.validate().is_ok());
    }

    #[test]
    fn deferred_frame_graph_pass_order() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        GBufferFeature.build(&mut graph, &world);
        DeferredLightingFeature.build(&mut graph, &world);
        TonemapFeature::new().build(&mut graph, &world);

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        CompositeFeature.build(&mut graph, &world);
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);
        assert_eq!(
            names,
            vec!["gbuffer", "deferred_lighting", "tonemap", "composite"]
        );
    }
}

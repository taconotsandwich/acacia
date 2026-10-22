use super::*;

mod gbuffer;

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

/// Fullscreen deferred lighting pass with Cook-Torrance BRDF. Reads the
/// gbuffer textures and produces an HDR color output.
pub struct DeferredLightingFeature;

impl RenderFeature for DeferredLightingFeature {
    fn id(&self) -> &'static str {
        "acacia::deferred_lighting"
    }

    // The deferred path shades its opaque geometry here, and needs it.
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn required_by(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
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
            PipelineSlot::Depth("depth".into()),
            PipelineSlot::Buffer("light_buffer".into()),
            // Optional: PipelineSlot::Color("ao_blurred") -- from SSAO
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        if !graph.has_resource("depth_linear") {
            acacia_post::DepthCopyFeature.build(graph, world);
        }
        let hdr_format = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .hdr_format;

        let multisampled = graph.sample_count() > 1;
        graph.add_pass("deferred_lighting", |b| {
            b.read("albedo");
            b.read("normal");
            b.read("metallic_roughness");
            b.read("emissive");
            // Positions come from the depth (its resolve when multisampled).
            // Only the pixels the gbuffer pass drew are shaded; the rest keep
            // the camera's clear. Single-sampled the shader discards the far
            // plane; multisampled the pass depth tests each sample as well.
            b.read("depth");
            if multisampled {
                b.read_depth("depth");
            }

            // Optional: SSAO ambient occlusion
            let has_ssao = b.has_resource("ao_blurred");
            if has_ssao {
                b.read("ao_blurred");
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
                let Some(light_buffer) = world.get_resource::<LightBuffer3D>() else {
                    tracing::warn!("deferred_lighting: LightBuffer3D missing");
                    return;
                };

                let Ok(camera) = res.buffers.get(camera_ub.buffer) else {
                    return;
                };
                let Ok(lights) = res.buffers.get(light_buffer.buffer) else {
                    return;
                };
                let Ok(scene_bg) = res.gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                    label: Some("deferred_scene"),
                    layout: &pipeline_res.scene_bg_layout,
                    entries: &[
                        acacia_gpu::api::BindGroupEntry {
                            binding: 0,
                            resource: camera.as_entire_binding(),
                        },
                        acacia_gpu::api::BindGroupEntry {
                            binding: 1,
                            resource: lights.as_entire_binding(),
                        },
                    ],
                }) else {
                    tracing::warn!("deferred_lighting: scene bind group creation failed");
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
                let Some(&depth_id) = res.resource_names.get("depth") else {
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
                let Some(depth_handle) = res.allocations.texture_handle(depth_id) else {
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
                let Ok(depth_texture) = res.textures.texture(depth_handle) else {
                    return;
                };
                let depth_view =
                    depth_texture.create_view(&acacia_gpu::api::TextureViewDescriptor {
                        label: Some("gbuffer_depth_view"),
                        aspect: acacia_gpu::api::TextureAspect::DepthOnly,
                        ..Default::default()
                    });


                // Resolve shadow atlas texture view only when this graph pass
                // declared a shadow read. The no-shadow pipeline has no shadow bindings at group 2.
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
                            texture.create_view(&acacia_gpu::api::TextureViewDescriptor {
                                label: Some("shadow_cascades_array_view"),
                                dimension: Some(acacia_gpu::api::TextureViewDimension::D2Array),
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
                            texture.create_view(&acacia_gpu::api::TextureViewDescriptor {
                                label: Some("shadow_point_cubes_cube_array_view"),
                                dimension: Some(acacia_gpu::api::TextureViewDimension::CubeArray),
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
                            texture.create_view(&acacia_gpu::api::TextureViewDescriptor {
                                label: Some("shadow_spot_array_view"),
                                dimension: Some(acacia_gpu::api::TextureViewDimension::D2Array),
                                ..Default::default()
                            })
                        })
                } else {
                    None
                };

                let Ok(sampler) = res.gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
                    label: Some("gbuffer_sampler"),
                    mag_filter: acacia_gpu::api::FilterMode::Nearest,
                    min_filter: acacia_gpu::api::FilterMode::Nearest,
                    ..Default::default()
                }) else {
                    tracing::warn!("deferred_lighting: gbuffer sampler creation failed");
                    return;
                };

                let Ok(gbuffer_bg) = res
                    .gpu

                    .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                        label: Some("gbuffer_textures"),
                        layout: &pipeline_res.gbuffer_bg_layout,
                        entries: &[
                            acacia_gpu::api::BindGroupEntry {
                                binding: 0,
                                resource: acacia_gpu::api::BindingResource::TextureView(albedo_view),
                            },
                            acacia_gpu::api::BindGroupEntry {
                                binding: 1,
                                resource: acacia_gpu::api::BindingResource::TextureView(normal_view),
                            },
                            acacia_gpu::api::BindGroupEntry {
                                binding: 2,
                                resource: acacia_gpu::api::BindingResource::TextureView(mr_view),
                            },
                            acacia_gpu::api::BindGroupEntry {
                                binding: 3,
                                resource: acacia_gpu::api::BindingResource::TextureView(emissive_view),
                            },
                            acacia_gpu::api::BindGroupEntry {
                                binding: 4,
                                resource: acacia_gpu::api::BindingResource::Sampler(&sampler),
                            },
                            acacia_gpu::api::BindGroupEntry {
                                binding: 5,
                                resource: acacia_gpu::api::BindingResource::TextureView(&depth_view),
                            },

                        ],
                    })
                else {
                    tracing::warn!("deferred_lighting: gbuffer bind group creation failed");
                    return;
                };

                // A guaranteed 1-layer `D2Array` depth view used for binding 3
                // when no real cascade array exists (fallback path), so the
                // single lit pipeline's layout is always satisfied. The shader
                // never samples it because `use_cascade_array` is 0 there.
                let dummy_cascade_array = if shadow_cascades_view.is_none() {
                    let Ok(texture) = res.gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
                        label: Some("shadow_cascades_dummy"),
                        size: acacia_gpu::api::Extent3d {
                            width: 1,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: acacia_gpu::api::TextureDimension::D2,
                        format: acacia_gpu::api::TextureFormat::Depth32Float,
                        usage: acacia_gpu::api::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    }) else {
                        tracing::warn!("deferred_lighting: cascade dummy texture creation failed");
                        return;
                    };
                    let view = texture.create_view(&acacia_gpu::api::TextureViewDescriptor {
                        label: Some("shadow_cascades_dummy_view"),
                        dimension: Some(acacia_gpu::api::TextureViewDimension::D2Array),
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
                    let Ok(texture) = res.gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
                        label: Some("shadow_point_cubes_dummy"),
                        size: acacia_gpu::api::Extent3d {
                            width: 1,
                            height: 1,
                            depth_or_array_layers: 6,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: acacia_gpu::api::TextureDimension::D2,
                        format: acacia_gpu::api::TextureFormat::Depth32Float,
                        usage: acacia_gpu::api::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    }) else {
                        tracing::warn!("deferred_lighting: point dummy texture creation failed");
                        return;
                    };
                    let view = texture.create_view(&acacia_gpu::api::TextureViewDescriptor {
                        label: Some("shadow_point_cubes_dummy_view"),
                        dimension: Some(acacia_gpu::api::TextureViewDimension::CubeArray),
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
                    let Ok(texture) = res.gpu.create_texture(&acacia_gpu::api::TextureDescriptor {
                        label: Some("shadow_spot_array_dummy"),
                        size: acacia_gpu::api::Extent3d {
                            width: 1,
                            height: 1,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: acacia_gpu::api::TextureDimension::D2,
                        format: acacia_gpu::api::TextureFormat::Depth32Float,
                        usage: acacia_gpu::api::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    }) else {
                        tracing::warn!("deferred_lighting: spot dummy texture creation failed");
                        return;
                    };
                    let view = texture.create_view(&acacia_gpu::api::TextureViewDescriptor {
                        label: Some("shadow_spot_array_dummy_view"),
                        dimension: Some(acacia_gpu::api::TextureViewDimension::D2Array),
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
                        res.gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
                            label: Some("shadow_comparison_sampler"),
                            compare: Some(acacia_gpu::api::CompareFunction::LessEqual),
                            mag_filter: acacia_gpu::api::FilterMode::Linear,
                            min_filter: acacia_gpu::api::FilterMode::Linear,
                            ..Default::default()
                        }).ok()?;

                    res.gpu

                            .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                                label: Some("shadow_data"),
                                layout: shadow_bg_layout,
                                entries: &[
                                    acacia_gpu::api::BindGroupEntry {
                                        binding: 0,
                                        resource: acacia_gpu::api::BindingResource::TextureView(atlas_view),
                                    },
                                    acacia_gpu::api::BindGroupEntry {
                                        binding: 1,
                                        resource: acacia_gpu::api::BindingResource::Sampler(&shadow_sampler),
                                    },
                                    acacia_gpu::api::BindGroupEntry {
                                        binding: 2,
                                        resource: shadow_ub.as_entire_binding(),
                                    },
                                    acacia_gpu::api::BindGroupEntry {
                                        binding: 3,
                                        resource: acacia_gpu::api::BindingResource::TextureView(
                                            cascade_array_view,
                                        ),
                                    },
                                    acacia_gpu::api::BindGroupEntry {
                                        binding: 4,
                                        resource: acacia_gpu::api::BindingResource::TextureView(
                                            point_cube_array_view,
                                        ),
                                    },
                                    acacia_gpu::api::BindGroupEntry {
                                        binding: 5,
                                        resource: acacia_gpu::api::BindingResource::TextureView(
                                            spot_array_view,
                                        ),
                                    },
                                ],
                            })
                            .ok()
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
                    let params_buf = pipeline_res
                        .ibl_params
                        .write(res.gpu, bytemuck::bytes_of(&params), |buffer, bytes| {
                            ctx.write_buffer(buffer, 0, bytes);
                        })
                        .ok()?;

                    res.gpu

                            .create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                                label: Some("ibl_bg"),
                                layout: &pipeline_res.ibl_bg_layout,
                                entries: &[
                                    acacia_gpu::api::BindGroupEntry {
                                        binding: 0,
                                        resource: acacia_gpu::api::BindingResource::TextureView(&env.view),
                                    },
                                    acacia_gpu::api::BindGroupEntry {
                                        binding: 1,
                                        resource: acacia_gpu::api::BindingResource::Sampler(&env.sampler),
                                    },
                                    acacia_gpu::api::BindGroupEntry {
                                        binding: 2,
                                        resource: acacia_gpu::api::BindingResource::TextureView(&brdf.view),
                                    },
                                    acacia_gpu::api::BindGroupEntry {
                                        binding: 3,
                                        resource: acacia_gpu::api::BindingResource::Sampler(&brdf.sampler),
                                    },
                                    acacia_gpu::api::BindGroupEntry {
                                        binding: 4,
                                        resource: params_buf.as_entire_binding(),
                                    },
                                    acacia_gpu::api::BindGroupEntry {
                                        binding: 5,
                                        resource: acacia_gpu::api::BindingResource::TextureView(
                                            &irradiance.view,
                                        ),
                                    },
                                    acacia_gpu::api::BindGroupEntry {
                                        binding: 6,
                                        resource: acacia_gpu::api::BindingResource::Sampler(
                                            &irradiance.sampler,
                                        ),
                                    },
                                ],
                            })
                            .ok()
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

                let pass = ctx.pass();
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &gbuffer_bg, &[]);
                pass.set_bind_group(1, &scene_bg, &[]);
                if let Some(shadow_bg) = shadow_bg.as_ref() {
                    pass.set_bind_group(2, shadow_bg, &[]);
                } else if ibl_bg.is_some() {
                    // Fill the empty slot reserved by the IBL pipeline
                    // layout so wgpu's bind-group-coverage check passes.
                    pass.set_bind_group(2, &pipeline_res.empty_bg, &[]);
                }
                if let Some(ibl_bg) = ibl_bg.as_ref() {
                    pass.set_bind_group(3, ibl_bg, &[]);
                }

                pass.draw(0..3, 0..1);
            });
        });
    }
}

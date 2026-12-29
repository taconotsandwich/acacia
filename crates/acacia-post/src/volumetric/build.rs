use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::api::{BindGroupDescriptor, BindGroupEntry, BindingResource, Buffer, BufferInitDescriptor};
use acacia_light3d::shadow::ShadowUniformBuffer;
use acacia_render::engine::RhiRenderGraph;
use acacia_rhi::{BufferUsages, TextureViewDescriptor, TextureViewDimension};
use glam::{UVec3, Vec2};

use crate::pipeline_cache::PostPipelineKey;

use super::AcaciaVolumetricFeature;
use super::integrate::add_volumetric_integrate_pass;
use super::pipelines::{VolumetricClusterParamsPipeline, VolumetricScatterPipeline};
use super::resources::{
    BYTES_PER_CELL, LIGHT_CLUSTER_PARAMS_BYTES, VolumetricShaderPackages, active_camera_projection, active_camera_view,
};
use super::uniforms::{FroxelParamsGpu, VolumetricParamsGpu};

impl AcaciaVolumetricFeature {
    pub(super) fn build_passes(&self, graph: &mut RhiRenderGraph, world: &World) {
        if world
            .get_resource::<acacia_render::camera::CurrentRenderCameraOutput>()
            .is_some_and(|output| {
                !output
                    .environment_effects
                    .contains(acacia_render::EnvironmentEffects::FOG)
            })
        {
            return;
        }

        // The fog lands in the lit scene, so it needs the lights, `hdr` and
        // the depth each pixel sees.
        if !["hdr", "depth"].into_iter().all(|name| graph.has_resource(name)) {
            return;
        }

        let Some(light_buffer_handle) = world
            .get_resource::<acacia_light3d::SceneLightBuffer>()
            .map(|lights| lights.0)
        else {
            return;
        };

        let grid_x = self.config.grid_size.x;
        let grid_y = self.config.grid_size.y;
        let grid_z = self.config.grid_size.z;
        if grid_x == 0 || grid_y == 0 || grid_z == 0 {
            tracing::warn!("volumetric: grid size {grid_x}x{grid_y}x{grid_z} is empty, no fog");
            return;
        }

        let vw = graph.viewport_width();
        let vh = graph.viewport_height();
        let medium = world
            .get_resource::<acacia_render3d::VolumetricMedium>()
            .map(|medium| *medium)
            .unwrap_or_default();
        if medium.density <= 0.0 {
            return;
        }
        let density = medium.density;
        let scattering = medium.scattering;
        let absorption = medium.absorption;
        let anisotropy = medium.anisotropy;
        let grid_cells = u64::from(grid_x) * u64::from(grid_y) * u64::from(grid_z);
        let buffer_size = grid_cells * BYTES_PER_CELL;
        let shader_packages = Arc::new(VolumetricShaderPackages::from_world(world));

        // The light clusters' light lists. When all three cluster resources are
        // present we restrict local (point/spot) lights per froxel to its
        // cluster's list; otherwise we fall back to the flat light-buffer loop.
        // All three must exist together (the clustering pass produces them as a
        // unit).
        let clustered = graph.has_resource("light_clusters")
            && graph.has_resource("light_cluster_indices")
            && graph.has_resource("light_cluster_params");

        // Pass 0 (clustered only): copy `light_cluster_params` (storage) into a
        // uniform-capable buffer. The clustered scatter shader already binds
        // four storage buffers (light_buffer, froxel_grid, clusters,
        // light_indices) which is the device's downlevel limit, so the params
        // must come through a uniform binding rather than a fifth storage
        // buffer.
        if clustered {
            let cluster_shaders = Arc::clone(&shader_packages);
            let cluster_params = Arc::clone(&self.cluster_params);
            graph.add_compute_pass("volumetric_cluster_params", |b| {
                let src_id = b.read_buffer("light_cluster_params");
                let dst_id = b.write_buffer(
                    "volumetric_cluster_params",
                    acacia_rhi::BufferUsages::STORAGE
                        | acacia_rhi::BufferUsages::UNIFORM
                        | acacia_rhi::BufferUsages::COPY_DST,
                    LIGHT_CLUSTER_PARAMS_BYTES,
                );
                b.set_compute_execute(move |ctx, res| {
                    let Some(src) = res.allocations.buffer(src_id, res.buffers) else {
                        tracing::warn!("volumetric_cluster_params: source params unavailable");
                        return;
                    };
                    let Some(dst) = res
                        .allocations
                        .buffer_handle(dst_id)
                        .and_then(|h| res.buffers.get(h).ok())
                    else {
                        tracing::warn!("volumetric_cluster_params: dest params unavailable");
                        return;
                    };

                    let device = res.gpu;
                    let Some(package) = cluster_shaders.cluster_params.as_ref() else {
                        return;
                    };
                    let Ok(pipeline) = cluster_params.get_or_try_build(
                        PostPipelineKey::variant_only(device.supports_f16(), device.id()),
                        || VolumetricClusterParamsPipeline::build(device, package),
                    ) else {
                        return;
                    };
                    let Ok(bind_group) = device.create_bind_group(&BindGroupDescriptor {
                        lifetime: acacia_rhi::BindGroupLifetime::Transient,
                        label: Some("volumetric_cluster_params_bg"),
                        layout: &pipeline.layout,
                        entries: &[
                            BindGroupEntry {
                                binding: 0,
                                resource: src.as_entire_binding(),
                            },
                            BindGroupEntry {
                                binding: 1,
                                resource: dst.as_entire_binding(),
                            },
                        ],
                    }) else {
                        return;
                    };
                    let pass = ctx.pass();
                    pass.set_pipeline(&pipeline.pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups(1, 1, 1);
                });
            });
        }

        // Pass 1: Scatter – write light contributions into froxel grid.
        let scatter_shaders = Arc::clone(&shader_packages);
        let scatter_params = self.scatter_params.clone();
        let scatter = Arc::clone(&self.scatter);
        let scatter_clustered = Arc::clone(&self.scatter_clustered);
        graph.add_compute_pass("volumetric_scatter", |b| {
            // Read the maps imported for this output, including the local
            // arrays rendered once in the frame graph.
            const SHADOW_NAMES: [&str; 4] = [
                "shadow_atlas",
                "shadow_cascades",
                "shadow_point_cubes",
                "shadow_spot_array",
            ];
            let shadows: [Option<acacia_render::VirtualResourceId>; 4] =
                SHADOW_NAMES.map(|n| b.has_resource(n).then(|| b.read(n)));
            let cluster_ids = if clustered {
                Some((
                    b.read_buffer("volumetric_cluster_params"),
                    b.read_buffer("light_clusters"),
                    b.read_buffer("light_cluster_indices"),
                ))
            } else {
                None
            };
            let fg_id = b.write_buffer("froxel_grid", acacia_rhi::BufferUsages::STORAGE, buffer_size);
            b.set_compute_execute_with_world(move |ctx, world, res| {
                let Some(fg_handle) = res.allocations.buffer_handle(fg_id) else {
                    tracing::warn!("volumetric_scatter: froxel_grid handle missing");
                    return;
                };
                let Ok(light_buffer) = res.buffers.get(light_buffer_handle) else {
                    tracing::warn!("volumetric_scatter: light buffer lookup failed");
                    return;
                };
                let Ok(froxel_buffer) = res.buffers.get(fg_handle) else {
                    tracing::warn!("volumetric_scatter: froxel buffer lookup failed");
                    return;
                };

                // Resolve the light cluster buffers when the build step wired
                // them in. If any handle is missing at runtime (e.g. the
                // clustering pass did not execute) we drop back to the flat path
                // so the shader variant, layout and bind group stay consistent.
                // `params` is the uniform copy produced by the
                // `volumetric_cluster_params` prepass (bound as a uniform);
                // `clusters` and `indices` are the light clusters' storage buffers.
                let cluster_buffers: Option<(&Buffer, &Buffer, &Buffer)> =
                    if let Some((params_id, clusters_id, indices_id)) = cluster_ids {
                        let fp_params = res
                            .allocations
                            .buffer_handle(params_id)
                            .and_then(|h| res.buffers.get(h).ok());
                        let fp_clusters = res
                            .allocations
                            .buffer_handle(clusters_id)
                            .and_then(|h| res.buffers.get(h).ok());
                        let fp_indices = res
                            .allocations
                            .buffer_handle(indices_id)
                            .and_then(|h| res.buffers.get(h).ok());
                        match (fp_params, fp_clusters, fp_indices) {
                            (Some(p), Some(c), Some(i)) => Some((p, c, i)),
                            _ => {
                                tracing::warn!(
                                    "volumetric_scatter: cluster buffers wired but unavailable; \
                                     falling back to flat light loop"
                                );
                                None
                            }
                        }
                    } else {
                        None
                    };
                let clustered_active = cluster_buffers.is_some();

                let device = res.gpu;
                let (proj, near, far) = active_camera_projection(world);
                let inv_proj = proj.inverse();
                let view = active_camera_view(world);
                let inv_view = view.inverse();

                let shadow_view = |id: Option<acacia_render::VirtualResourceId>, dimension| {
                    let handle = res.allocations.texture_handle(id?)?;
                    let texture = res.textures.texture(handle).ok()?;
                    Some(texture.create_view(&TextureViewDescriptor {
                        label: Some("volumetric_shadow_view".into()),
                        dimension: Some(dimension),
                        ..Default::default()
                    }))
                };
                let [atlas_id, cascade_id, point_id, spot_id] = shadows;
                let shadow_atlas_view = shadow_view(atlas_id, TextureViewDimension::D2);
                let cascade_view = shadow_view(cascade_id, TextureViewDimension::D2Array);
                let point_view = shadow_view(point_id, TextureViewDimension::CubeArray);
                let spot_view = shadow_view(spot_id, TextureViewDimension::D2Array);
                let shadow_uniform_handle = world.get_resource::<ShadowUniformBuffer>().map(|res| res.buffer);
                let shadow_uniform_buffer = shadow_uniform_handle.and_then(|handle| res.buffers.get(handle).ok());

                let shadow_enabled = shadow_uniform_buffer.is_some()
                    && (shadow_atlas_view.is_some()
                        || cascade_view.is_some()
                        || point_view.is_some()
                        || spot_view.is_some());

                let params = VolumetricParamsGpu {
                    froxel: FroxelParamsGpu {
                        grid_size: UVec3::new(grid_x, grid_y, grid_z),
                        near,
                        far,
                        inv_proj,
                        viewport_size: Vec2::new(vw as f32, vh as f32),
                        _padding: Vec2::ZERO,
                    },
                    inv_view,
                    density,
                    scattering,
                    absorption,
                    shadow_enabled: if shadow_enabled { 1.0 } else { 0.0 },
                    anisotropy,
                };
                let Ok(params_buffer) = scatter_params.write(device, &params.encode(), |buffer, bytes| {
                    ctx.write_buffer(buffer, 0, bytes);
                }) else {
                    return;
                };

                let Some(scatter_package) = scatter_shaders.scatter(clustered_active) else {
                    return;
                };
                let scatter_cell = if clustered_active { &scatter_clustered } else { &scatter };
                let Ok(pipeline) = scatter_cell.get_or_try_build(
                    PostPipelineKey::variant_only(device.supports_f16(), device.id()),
                    || VolumetricScatterPipeline::build(device, scatter_package, clustered_active),
                ) else {
                    return;
                };

                let transmission = world
                    .get_resource::<acacia_light3d::AtmosphereTransmittance>()
                    .map(|value| *value)
                    .unwrap_or_default();
                let transmission_bytes: Vec<u8> = transmission
                    .lights
                    .iter()
                    .flatten()
                    .flat_map(|value| value.to_le_bytes())
                    .collect();
                let transmission_buffer = match device.create_buffer_init(&BufferInitDescriptor {
                    label: Some("volumetric_atmosphere_transmittance"),
                    contents: &transmission_bytes,
                    usage: BufferUsages::UNIFORM,
                }) {
                    Ok(buffer) => buffer,
                    Err(error) => {
                        tracing::error!("volumetric transmission: {error}");
                        return;
                    }
                };
                let sky = world.get_resource::<acacia_light3d::EnvironmentLighting>();
                let sh = sky.as_ref().map_or(&pipeline.no_sky, |sky| &sky.sh);
                let Ok(environment) = device.create_bind_group(&BindGroupDescriptor {
                    lifetime: acacia_rhi::BindGroupLifetime::Transient,
                    label: Some("volumetric_environment"),
                    layout: &pipeline.environment_layout,
                    entries: &[
                        BindGroupEntry {
                            binding: 20,
                            resource: transmission_buffer.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 18,
                            resource: sh.as_entire_binding(),
                        },
                    ],
                }) else {
                    return;
                };
                let atlas_view_ref = shadow_atlas_view.as_ref().unwrap_or(&pipeline.no_shadow_atlas);
                let shadow_uniform_binding = match shadow_uniform_buffer {
                    Some(buf) => buf.as_entire_binding(),
                    None => pipeline.no_shadow_uniforms.as_entire_binding(),
                };
                let mut bind_group_entries = vec![
                    BindGroupEntry {
                        binding: 0,
                        resource: params_buffer.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: light_buffer.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: froxel_buffer.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: BindingResource::TextureView(atlas_view_ref),
                    },
                    BindGroupEntry {
                        binding: 4,
                        resource: BindingResource::Sampler(&pipeline.shadow_sampler),
                    },
                    BindGroupEntry {
                        binding: 5,
                        resource: shadow_uniform_binding,
                    },
                ];
                for (binding, view) in [
                    (9, cascade_view.as_ref().unwrap_or(&pipeline.no_shadow_array)),
                    (10, point_view.as_ref().unwrap_or(&pipeline.no_shadow_cubes)),
                    (11, spot_view.as_ref().unwrap_or(&pipeline.no_shadow_array)),
                ] {
                    bind_group_entries.push(BindGroupEntry {
                        binding,
                        resource: BindingResource::TextureView(view),
                    });
                }
                if let Some((fp_params, fp_clusters, fp_indices)) = cluster_buffers {
                    bind_group_entries.push(BindGroupEntry {
                        binding: 6,
                        resource: fp_params.as_entire_binding(),
                    });
                    bind_group_entries.push(BindGroupEntry {
                        binding: 7,
                        resource: fp_clusters.as_entire_binding(),
                    });
                    bind_group_entries.push(BindGroupEntry {
                        binding: 8,
                        resource: fp_indices.as_entire_binding(),
                    });
                }
                let Ok(bind_group) = device.create_bind_group(&BindGroupDescriptor {
                    lifetime: acacia_rhi::BindGroupLifetime::Transient,
                    label: Some("volumetric_scatter_bg"),
                    layout: &pipeline.layout,
                    entries: &bind_group_entries,
                }) else {
                    return;
                };

                let wg_x = grid_x.div_ceil(4);
                let wg_y = grid_y.div_ceil(4);
                let wg_z = grid_z.div_ceil(4);

                let pass = ctx.pass();
                pass.set_pipeline(&pipeline.pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.set_bind_group(1, &environment, &[]);
                pass.dispatch_workgroups(wg_x, wg_y, wg_z);

                tracing::trace!(
                    "volumetric_scatter: dispatched {wg_x}x{wg_y}x{wg_z} workgroups \
                     ({grid_x}x{grid_y}x{grid_z} froxels)"
                );
            });
        });

        add_volumetric_integrate_pass(
            graph,
            [grid_x, grid_y, grid_z],
            [vw, vh],
            Arc::clone(&self.integrate),
            Arc::clone(&shader_packages),
            self.integrate_params.clone(),
        );
        if !graph.schedules_feature("acacia::sky") && !graph.schedules_feature("acacia::scene_color_copy") {
            crate::build_atmosphere_apply(graph, world);
        }
    }
}

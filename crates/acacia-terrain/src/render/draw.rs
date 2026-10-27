use super::*;

/// Walks every visible `Terrain3D` and issues `draw_indexed` per ring
/// against the per-terrain GPU textures. Shared between the three
/// render features so the per-tile loop lands in exactly one place.
///
/// Read-only on the world. Each output or frame-shadow use keeps its
/// terrain frame/ring streams; unchanged layer parameters stay shared.
/// A still use writes them once; bind groups are made each frame.
///
/// `view_bind_group_override` lets the shadow pass swap the
/// group-0 view binding for a per-cascade light-space view-projection
/// bind group. When `None` the resource's own `view_bind_group`
/// (which mirrors the active camera) is used — that path is what
/// GBuffer / Debug always take. `shadow_view_proj` supplies the
/// light-space culling frustum for a shadow cascade.
pub(crate) fn draw_terrain_passes(
    context: &mut acacia_render::RenderPassContext<'_>,
    world: &World,
    resources: &TerrainRenderResources,
    gpu: &GpuDevice,
    kind: TerrainPassKind<'_>,
    view_bind_group_override: Option<&acacia_gpu::api::BindGroup>,
    shadow_view_proj: Option<Mat4>,
) {
    // Collect terrain entities up-front so we never iterate
    // archetypes while holding refs into them.
    let terrains = terrain_draw_entities(world);
    if terrains.is_empty() {
        return;
    }

    let terrain_count = terrains.len();
    let uniform_use = match kind {
        TerrainPassKind::Shadow { uniform_use, .. } => uniform_use,
        _ => TerrainUniformUse::Output,
    };
    let output_uniforms = uniform_use.output_streams(world);
    let uniforms = output_uniforms.as_deref().unwrap_or(&resources.uniforms);

    let ring_aligned = align_dynamic_offset(
        std::mem::size_of::<RingUniform>() as u32,
        gpu.limits().min_uniform_buffer_offset_alignment,
    );
    let camera_xz = match kind {
        TerrainPassKind::Shadow { center, .. } => center,
        _ => camera_xz(world),
    };
    // Light the forward pass writes to `hdr` takes the exposure of the
    // camera this job draws for, as mesh lighting does.
    let pre_exposure = world
        .get_resource::<acacia_render::camera::CurrentRenderCameraOutput>()
        .map_or(1.0, |output| output.pre_exposure);
    // Shadow passes cull against the cascade's light-space frustum;
    // camera-space passes cull against the active Base camera. A
    // missing frustum disables culling for headless and test paths.
    let frustum = frustum_for_pass(world, kind, shadow_view_proj);

    let pipeline = match kind {
        TerrainPassKind::Forward(pipeline) => pipeline.clone(),
        TerrainPassKind::GBuffer => resources.gbuffer_pipeline.clone(),
        TerrainPassKind::Shadow { .. } => resources.shadow_pipeline.clone(),
        TerrainPassKind::Debug(color_format) => {
            let Some(pipeline) = resources.debug_pipeline_for(gpu, color_format) else {
                return;
            };
            pipeline
        }
    };
    context.pass().set_pipeline(&pipeline);
    let forward = matches!(kind, TerrainPassKind::Forward(_));
    let (frame_group, texture_group) = if forward { (2, 3) } else { (1, 2) };
    if !forward {
        let view_bg = view_bind_group_override.unwrap_or(&resources.view_bind_group);
        context.pass().set_bind_group(0, view_bg, &[]);
    }

    // Resolve the runtime render toggles once per pass. Missing
    // resource → spec-default values (everything off, threshold 0.5,
    // sharpness 4.0); the `TerrainRenderPlugin3D` installs the default
    // resource at startup so the `Option` only resolves to `None` in
    // headless tests that skip the render plugin.
    let render_settings = world
        .get_resource::<TerrainRenderSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();

    for (index, terrain_entity) in terrains.into_iter().enumerate() {
        let Some(uniform_index) = uniform_use.index(index, terrain_count) else {
            tracing::warn!("terrain uniform use exceeds index capacity");
            continue;
        };
        let Some(terrain) = world.get_component::<Terrain3D>(terrain_entity) else {
            continue;
        };
        let Some(storage) = world.get_component::<TerrainGpuStorage>(terrain_entity) else {
            continue;
        };
        let Some(textures) = storage.textures() else {
            continue;
        };
        let Some(terrain_data) = terrain.terrain_data.get() else {
            continue;
        };
        // The grid mesh is cached at the rendered resolution, which the
        // rings and the shader lay their vertices out on.
        let base_resolution = rendered_base_resolution(terrain.clipmap_base_resolution);
        let Some(grid_mesh) = resources.grid_meshes.get(&base_resolution) else {
            // No grid mesh cached for this resolution — prepare
            // system should have populated it. Skip rather than
            // crashing.
            tracing::trace!(
                "terrain render: no grid mesh cached for resolution {}; skipping",
                base_resolution,
            );
            continue;
        };

        let state = compute_clipmap_state(
            camera_xz,
            terrain.clipmap_levels,
            base_resolution,
            terrain.tile_world_size / base_resolution as f32,
        );
        if state.rings.is_empty() {
            continue;
        }

        // Build per-frame uniform. Triplanar + inline DEBUG_LOD
        // toggles are pulled from `TerrainRenderSettings` (resolved
        // above once per pass); spec §5 / §11 defaults map to
        // "everything off, threshold 0.5, sharpness 4.0" so the
        // GBuffer fragment shader keeps the planar XZ sample path
        // unless the resource flips a flag on.
        let frame = build_frame_uniform(
            &terrain,
            &terrain_data,
            &storage,
            render_settings,
            pre_exposure,
        );
        let frame_bytes = bytemuck::bytes_of(&frame);
        let frame_buffer =
            match stream_uniform(context, gpu, &uniforms.frame, uniform_index, frame_bytes) {
                Ok(buffer) => buffer,
                Err(error) => {
                    tracing::warn!(%error, "failed to allocate terrain frame uniform");
                    continue;
                }
            };

        // Build per-ring uniforms, packed with dynamic-offset
        // alignment so a single bind group + dynamic offset can
        // select any ring.
        let ring_count = state.rings.len() as u32;
        let ring_buffer_size = (ring_count * ring_aligned) as u64;
        let mut ring_bytes = vec![0u8; ring_buffer_size as usize];
        // `last_index` flags the outermost (coarsest) ring so the
        // vertex shader's LOD transition blend can short-circuit:
        // there is no next-coarser ring at that level to mix toward.
        // Spec §5 "LOD Transition Blending".
        let last_ring_index = state.rings.len().saturating_sub(1);
        for (i, ring) in state.rings.iter().enumerate() {
            let offset = i * ring_aligned as usize;
            let ring_uniform = RingUniform {
                world_offset: ring.world_offset.to_array(),
                cell_scale: ring.cell_scale,
                lod_level: ring.lod_level,
                heightmap_uv_offset: ring.heightmap_uv_offset.to_array(),
                heightmap_uv_scale: ring.heightmap_uv_scale.to_array(),
                base_resolution,
                is_outermost: if i == last_ring_index { 1 } else { 0 },
                _padding: [0, 0],
            };
            let bytes = bytemuck::bytes_of(&ring_uniform);
            ring_bytes[offset..offset + bytes.len()].copy_from_slice(bytes);
        }
        let ring_buffer =
            match stream_uniform(context, gpu, &uniforms.ring, uniform_index, &ring_bytes) {
                Ok(buffer) => buffer,
                Err(error) => {
                    tracing::warn!(%error, "failed to allocate terrain ring uniform");
                    continue;
                }
            };

        // Per-terrain layer params uniform: feeds the fragment-shader
        // height-weighted blend (`height_blend` in `terrain_fragment.wgsl`).
        // Entries past `terrain_data.layers.len()` are left at their
        // `Default` (height_scale = 0.5, etc.); the shader iterates
        // only `frame.num_layers` slots so the extras are unread.
        let mut layer_params_uniform = LayerParamsUniform::default();
        for (i, layer) in terrain_data.layers.iter().take(16).enumerate() {
            layer_params_uniform.params[i] = LayerParams {
                tiling: layer.tiling.to_array(),
                roughness: layer.roughness,
                height_scale: layer.height_scale,
            };
        }
        let layer_bytes = bytemuck::bytes_of(&layer_params_uniform);
        let layer_params_buffer =
            match stream_uniform(context, gpu, &resources.layer_params, index, layer_bytes) {
                Ok(buffer) => buffer,
                Err(error) => {
                    tracing::warn!(%error, "failed to allocate terrain layer parameters");
                    continue;
                }
            };

        // group 1: frame uniform (binding 0, fixed) + ring uniform
        // (binding 1, dynamic offset) + layer params uniform
        // (binding 2, fixed; fragment-only).
        let frame_ring_bg = match gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.terrain.frame_ring_bg"),
            layout: &resources.frame_ring_bgl,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: frame_buffer.as_entire_binding(),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::Buffer(
                        acacia_gpu::api::BufferBinding {
                            buffer: &ring_buffer,
                            offset: 0,
                            // Only one ring is visible at a time via the
                            // dynamic offset; size matches one ring.
                            size: acacia_gpu::api::BufferSize::new(
                                std::mem::size_of::<RingUniform>() as u64,
                            ),
                        },
                    ),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 2,
                    resource: layer_params_buffer.as_entire_binding(),
                },
            ],
        }) {
            Ok(bind_group) => bind_group,
            Err(error) => {
                tracing::warn!(%error, "failed to create terrain frame bind group");
                continue;
            }
        };

        // group 2: texture arrays (heightmap, splatmap, layer
        // albedo/normal) + samplers. Identical layout for every
        // pass — the shadow pipeline only reads bindings 0+1 but
        // binds the rest for layout compatibility.
        let heightmap_view =
            textures
                .heightmap
                .create_view(&acacia_gpu::api::TextureViewDescriptor {
                    label: Some("acacia.terrain.heightmap.view"),
                    dimension: Some(acacia_gpu::api::TextureViewDimension::D2Array),
                    ..Default::default()
                });
        let splatmap_view =
            textures
                .splatmap
                .create_view(&acacia_gpu::api::TextureViewDescriptor {
                    label: Some("acacia.terrain.splatmap.view"),
                    dimension: Some(acacia_gpu::api::TextureViewDimension::D2Array),
                    ..Default::default()
                });
        let layer_albedo_view =
            textures
                .layer_albedo
                .create_view(&acacia_gpu::api::TextureViewDescriptor {
                    label: Some("acacia.terrain.layer_albedo.view"),
                    dimension: Some(acacia_gpu::api::TextureViewDimension::D2Array),
                    ..Default::default()
                });
        let layer_normal_view =
            textures
                .layer_normal
                .create_view(&acacia_gpu::api::TextureViewDescriptor {
                    label: Some("acacia.terrain.layer_normal.view"),
                    dimension: Some(acacia_gpu::api::TextureViewDimension::D2Array),
                    ..Default::default()
                });
        // Per-tile precomputed world-space normal map (spec §5 / §11
        // `TERRAIN_PRECOMPUTED_NORMALS`). Same per-tile array-layer
        // layout as the heightmap so the vertex stage's
        // `tile_slot_map` lookup doubles as the normal-map slot
        // index. Unloaded slots carry zero-init bytes — the runtime
        // gates this binding's sample against
        // `frame.use_precomputed_normals` (set elsewhere in this
        // function based on whether any slot has uploaded data), so
        // sampling the zero-init memory never happens.
        let terrain_normal_view =
            textures
                .terrain_normal
                .create_view(&acacia_gpu::api::TextureViewDescriptor {
                    label: Some("acacia.terrain.terrain_normal.view"),
                    dimension: Some(acacia_gpu::api::TextureViewDimension::D2Array),
                    ..Default::default()
                });
        // The slot map buffer must exist (rebuilt by the upload
        // system after slot writes). If it's missing, skip this
        // terrain — the BGL binding 7 has no fallback.
        let Some(slot_map_buf) = storage.slot_map_buffer() else {
            tracing::trace!(
                "terrain render: slot map buffer not ready for terrain {terrain_entity:?}; \
                 skipping",
            );
            continue;
        };
        // The hole-mask buffer is allocated alongside the slot map
        // by the upload system. The BGL binding 8 declaration is a
        // hard requirement (read_only storage with no fallback);
        // skip the terrain when it has not been built yet — the
        // following frame will catch the next ensure call.
        let Some(hole_mask_buf) = storage.hole_mask_buffer() else {
            tracing::trace!(
                "terrain render: hole mask buffer not ready for terrain {terrain_entity:?}; \
                 skipping",
            );
            continue;
        };
        let texture_bg = match gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.terrain.texture_bg"),
            layout: &resources.texture_bgl,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::TextureView(&heightmap_view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::Sampler(&resources.linear_sampler),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 2,
                    resource: acacia_gpu::api::BindingResource::TextureView(&splatmap_view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 3,
                    resource: acacia_gpu::api::BindingResource::Sampler(&resources.linear_sampler),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 4,
                    resource: acacia_gpu::api::BindingResource::TextureView(&layer_albedo_view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 5,
                    resource: acacia_gpu::api::BindingResource::TextureView(&layer_normal_view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 6,
                    resource: acacia_gpu::api::BindingResource::Sampler(&resources.linear_sampler),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 7,
                    resource: slot_map_buf.as_entire_binding(),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 8,
                    resource: hole_mask_buf.as_entire_binding(),
                },
                // Binding 9: precomputed normal map (spec §5 / §11
                // `TERRAIN_PRECOMPUTED_NORMALS`). Now wired to the
                // dedicated `terrain_normal` texture populated by
                // `upload_tile_normal_map` from the tile's normal-map
                // payload. The vertex stage gates its sample against
                // `frame.use_precomputed_normals` until the first
                // baked tile upload completes.
                acacia_gpu::api::BindGroupEntry {
                    binding: 9,
                    resource: acacia_gpu::api::BindingResource::TextureView(&terrain_normal_view),
                },
            ],
        }) {
            Ok(bind_group) => bind_group,
            Err(error) => {
                tracing::warn!(%error, "failed to create terrain texture bind group");
                continue;
            }
        };

        context
            .pass()
            .set_bind_group(texture_group, &texture_bg, &[]);
        context
            .pass()
            .set_index_buffer(grid_mesh.index_buffer.slice(..), grid_mesh.index_format);

        for (ring_idx, ring) in state.rings.iter().enumerate() {
            // Frustum-cull rings whose bounding sphere is entirely
            // outside the view. Bounding sphere centre = ring centre
            // at the height-range midpoint; radius covers half the
            // ring's XZ extent + the height-range half-extent so
            // even tall terrain near a ring corner stays inside.
            if let Some(ref frustum) = frustum {
                if !ring_in_frustum(frustum, terrain_data.height_range, ring, base_resolution) {
                    continue;
                }
            }
            let dyn_offset = (ring_idx as u32) * ring_aligned;
            context
                .pass()
                .set_bind_group(frame_group, &frame_ring_bg, &[dyn_offset]);
            context
                .pass()
                .draw_indexed(0..grid_mesh.index_count, 0, 0..1);
        }
    }
}

pub(super) fn ring_in_frustum(
    frustum: &Frustum,
    height_range: (f32, f32),
    ring: &crate::clipmap::ClipmapRingInstance,
    base_resolution: u32,
) -> bool {
    let extent = ring.cell_scale * base_resolution as f32;
    let centre_x = ring.world_offset.x + extent * 0.5;
    let centre_z = ring.world_offset.y + extent * 0.5;
    let half_height = (height_range.1 - height_range.0) * 0.5;
    let centre_y = (height_range.0 + height_range.1) * 0.5;
    // Radius = sqrt(2) * half_extent_xz + half_height
    // covers a corner-of-XZ-square + top-of-height case.
    let half_extent_xz = extent * 0.5;
    let radius = (half_extent_xz * std::f32::consts::SQRT_2) + half_height;
    let centre = glam::Vec3::new(centre_x, centre_y, centre_z);
    frustum.contains_sphere(centre, radius)
}

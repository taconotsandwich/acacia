use super::*;

/// Allocate frame-owned shadow slots and prepare local-light projections.
/// Directional cascades are fitted and uploaded by the output preparer.
#[allow(clippy::too_many_arguments)]
pub fn prepare_shadows(
    cameras: Query<'_, (Entity, &Camera3D, &GlobalTransform3D), Active>,
    exclusive: Option<Res<'_, ExclusiveCamera3D>>,
    directional_lights: Query<'_, (Entity, &DirectionalLight3D, &GlobalTransform3D), Active>,
    point_lights: Query<'_, (Entity, &PointLight3D, &GlobalTransform3D), Active>,
    spot_lights: Query<'_, (Entity, &SpotLight3D, &GlobalTransform3D), Active>,
    config: Option<Res<ShadowConfig>>,
    state: Option<ResMut<ShadowState>>,
    mut shadow_pipeline: Option<ResMut<ShadowDepthPipelineRes>>,
    gpu: Option<Res<GpuDevice>>,
    buffers: Option<Res<BufferStore>>,
    uploads: Option<ResMut<FrameUploadBatch>>,
) {
    let Some(mut state) = state else {
        return;
    };
    // Slots left from an earlier frame would point lights at shadow maps
    // this frame does not render.
    state.light_slots.clear();
    state.cascades.clear();
    state.local_shadows.clear();
    if let Some(pipeline) = shadow_pipeline.as_deref_mut() {
        pipeline.prepared_frame = None;
    }

    let (Some(config), Some(mut shadow_pipeline), Some(gpu), Some(buffers), Some(mut uploads)) =
        (config, shadow_pipeline, gpu, buffers, uploads)
    else {
        return;
    };

    let has_camera = cameras
        .iter()
        .any(|(entity, _, _)| ExclusiveCamera3D::admits(exclusive.as_deref(), entity));
    let csm_light = directional_lights
        .iter()
        .take(MAX_LIGHTS_3D)
        .find(|(_, light, _)| light.casts_shadows);
    let atlas_size = config.atlas_size.max(1);

    let cascade_count = if has_camera && csm_light.is_some() {
        config.cascade_count.clamp(1, MAX_CASCADES as u32)
    } else {
        0
    };
    let atlas_cascade_count = cascade_count.min(atlas_size);

    // Cascades render via the multiview cascade-array path when the device
    // supports multiview and there is at least one cascade; otherwise they tile
    // the 2D atlas alongside the locals. `ShadowFeature::build` makes the same
    // choice from `MultiviewSupport` (seeded from this same device capability),
    // so the depth render path and the lit sampling path always agree.
    let use_cascade_array = cascade_count > 0 && supports_multiview_views(&gpu, cascade_count);
    let shadow_cascade_count = if use_cascade_array {
        cascade_count
    } else {
        atlas_cascade_count
    };

    // Point lights render their six faces into the `shadow_point_cubes` depth
    // cube-array (one multiview pass per light) when the device supports
    // multiview; otherwise the faces tile the 2D atlas (fallback). Same gate as
    // the cascades so `ShadowFeature::build`'s build-time choice always agrees.
    let use_point_cube_array = supports_multiview_views(&gpu, POINT_SHADOW_FACE_COUNT);

    // Spot lights render into per-spot layers of the `shadow_spot_array` depth
    // array, batched into windowed multiview passes of `SPOT_MULTIVIEW_VIEWS`
    // views; otherwise each spot tiles the 2D atlas (fallback). Same gate as the
    // cascades so `ShadowFeature::build`'s build-time choice always agrees.
    let use_spot_array = supports_multiview_views(&gpu, SPOT_MULTIVIEW_VIEWS);

    let mut planned_local_slots = 0u32;
    for _ in point_lights
        .iter()
        .filter(|(_, light, _)| light.casts_shadows)
    {
        if planned_local_slots + POINT_SHADOW_FACE_COUNT <= MAX_LOCAL_SHADOW_SLOTS as u32 {
            planned_local_slots += POINT_SHADOW_FACE_COUNT;
        }
    }
    for _ in spot_lights
        .iter()
        .filter(|(_, light, _)| light.casts_shadows)
    {
        if planned_local_slots < MAX_LOCAL_SHADOW_SLOTS as u32 {
            planned_local_slots += 1;
        }
    }

    // In the multiview path the cascades leave the atlas entirely, so the atlas
    // packs only the locals and they tile from index 0 (no cascade offset). In
    // the fallback path the atlas packs cascades followed by locals.
    let atlas_tile_offset = if use_cascade_array {
        0
    } else {
        atlas_cascade_count
    };
    let layout = compute_shadow_atlas_layout(atlas_size, atlas_tile_offset + planned_local_slots);
    let cascade_resolution = cascade_array_resolution(&config, shadow_cascade_count.max(1));

    if let Some((_, _, transform)) = csm_light {
        state.light_direction = (transform.rotation * Vec3::Z).normalize();
    }

    // The cascades belong to the primary directional light.
    if cascade_count > 0 {
        if let Some((sun, _, _)) = csm_light {
            state.light_slots.push(LightShadowSlots {
                light: sun,
                start: 0,
                count: shadow_cascade_count,
            });
        }
    }

    // `prepare_lights` packs the directional, point and spot lights in this
    // order and stops at `MAX_LIGHTS_3D`, so `light_count` follows each
    // light's index there and no slot goes to a light it leaves out.
    let mut light_count = directional_lights.iter().count().min(MAX_LIGHTS_3D);

    let mut next_local_shadow_slot = 0u32;
    let mut next_point_cube_index = 0u32;
    let mut next_spot_array_index = 0u32;
    // Spot VPs accumulated per multiview window for upload (array path only).
    let mut spot_window_vps: Vec<Vec<Mat4>> = vec![Vec::new(); SPOT_MULTIVIEW_WINDOWS as usize];
    for (entity, light, transform) in point_lights.iter() {
        if light_count >= MAX_LIGHTS_3D {
            break;
        }

        let light_index = light_count as u32;
        light_count += 1;
        if !light.casts_shadows {
            continue;
        }
        let position = transform.position;

        // The cube path budgets `MAX_POINT_SHADOWS` lights (six layers each); the
        // atlas path budgets `MAX_LOCAL_SHADOW_SLOTS` face tiles. Each point light
        // still consumes six consecutive local slots in both paths so the
        // shader's `slot_start / 6` recovers the cube array index.
        let fits = if use_point_cube_array {
            next_point_cube_index < MAX_POINT_SHADOWS
        } else {
            next_local_shadow_slot + POINT_SHADOW_FACE_COUNT <= MAX_LOCAL_SHADOW_SLOTS as u32
        };

        if fits {
            let slot_start = next_local_shadow_slot;
            let cube_index = next_point_cube_index;
            for face_index in 0..POINT_SHADOW_FACE_COUNT {
                let local_slot = slot_start + face_index;
                let tile_index = atlas_tile_offset + local_slot;
                // Cube path: the face occupies a full cube-array layer, so its
                // viewport spans the layer and the uv_rect is the full square
                // (the lit shader samples by direction, not uv). Fallback path:
                // each face is an atlas tile.
                let (viewport, uv_rect) = if use_point_cube_array {
                    (
                        [
                            0,
                            0,
                            shadow_pipeline.point_cube_resolution,
                            shadow_pipeline.point_cube_resolution,
                        ],
                        [0.0, 0.0, 1.0, 1.0],
                    )
                } else {
                    (
                        shadow_tile_viewport(layout, tile_index),
                        shadow_tile_uv_rect(layout, tile_index),
                    )
                };
                state.local_shadows.push(LocalShadowData {
                    view_proj: compute_point_light_view_proj(position, face_index, light.range),
                    viewport,
                    uv_rect,
                    light_index,
                    face_index,
                    kind: LocalShadowKind::PointFace,
                    point_cube_index: cube_index,
                    spot_array_index: 0,
                });
            }
            next_local_shadow_slot += POINT_SHADOW_FACE_COUNT;
            state.light_slots.push(LightShadowSlots {
                light: entity,
                start: slot_start,
                count: POINT_SHADOW_FACE_COUNT,
            });

            if use_point_cube_array {
                // Upload this light's six cube-convention face VPs into its
                // padded sub-range of the point-cube VP uniform buffer.
                shadow_pipeline.upload_point_cube_view_projections(
                    &mut uploads,
                    &buffers,
                    cube_index,
                    position,
                    light.range,
                );
                next_point_cube_index += 1;
            }
        }
    }

    for (entity, light, transform) in spot_lights.iter() {
        if light_count >= MAX_LIGHTS_3D {
            break;
        }

        let light_index = light_count as u32;
        light_count += 1;
        if !light.casts_shadows {
            continue;
        }
        let position = transform.position;
        let direction = transform.rotation * Vec3::Z;

        // The array path budgets `MAX_SPOT_SHADOWS` spot layers; the atlas path
        // budgets `MAX_LOCAL_SHADOW_SLOTS` tiles (shared with point faces). Each
        // spot still consumes one local slot in both paths so the lit shader reads
        // its VP from `local_light_vp[slot]`.
        let fits = if use_spot_array {
            next_spot_array_index < MAX_SPOT_SHADOWS
                && next_local_shadow_slot < MAX_LOCAL_SHADOW_SLOTS as u32
        } else {
            next_local_shadow_slot < MAX_LOCAL_SHADOW_SLOTS as u32
        };

        if fits {
            let slot_start = next_local_shadow_slot;
            let tile_index = atlas_tile_offset + slot_start;
            let spot_vp =
                compute_spot_light_view_proj(position, direction, light.outer_angle, light.range);
            let spot_layer = next_spot_array_index;
            // Array path: the spot owns a full array layer, so its viewport spans
            // the layer and the lit shader samples by layer. The layer index is
            // carried in `uv_rect.x` (encoded as a float) -- `uv_rect` is otherwise
            // unused on the array path. Fallback path: the spot is an atlas tile.
            let (viewport, uv_rect) = if use_spot_array {
                (
                    [
                        0,
                        0,
                        shadow_pipeline.spot_array_resolution,
                        shadow_pipeline.spot_array_resolution,
                    ],
                    [spot_layer as f32, 0.0, 0.0, 0.0],
                )
            } else {
                (
                    shadow_tile_viewport(layout, tile_index),
                    shadow_tile_uv_rect(layout, tile_index),
                )
            };
            state.local_shadows.push(LocalShadowData {
                view_proj: spot_vp,
                viewport,
                uv_rect,
                light_index,
                face_index: 0,
                kind: LocalShadowKind::Spot,
                point_cube_index: 0,
                spot_array_index: spot_layer,
            });
            next_local_shadow_slot += 1;
            state.light_slots.push(LightShadowSlots {
                light: entity,
                start: slot_start,
                count: 1,
            });

            if use_spot_array {
                // Accumulate this spot's VP into its multiview window (window-local
                // order matches the layer's position within the window).
                let window = (spot_layer / SPOT_MULTIVIEW_VIEWS) as usize;
                spot_window_vps[window].push(spot_vp);
                next_spot_array_index += 1;
            }
        }
    }

    if use_spot_array {
        // Upload each non-empty spot window's view-projections. A window is
        // rendered in one multiview pass broadcasting casters across its layers.
        for (window_index, vps) in spot_window_vps.iter().enumerate() {
            if vps.is_empty() {
                continue;
            }
            shadow_pipeline.upload_spot_view_projections(
                &mut uploads,
                &buffers,
                window_index as u32,
                vps,
            );
        }
    }

    shadow_pipeline.prepared_frame = Some(super::output::ShadowFrameSetup {
        cascade_count: shadow_cascade_count,
        cascade_resolution,
        layout,
        paths: pipeline::ShadowSamplingPaths {
            cascade_array: use_cascade_array,
            point_cube_array: use_point_cube_array,
            spot_array: use_spot_array,
        },
    });
}

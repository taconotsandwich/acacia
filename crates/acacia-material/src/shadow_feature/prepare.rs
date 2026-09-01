use super::*;

/// Compute the 8 corners of a frustum sub-slice between `near_split` and
/// `far_split` in world space, given the inverse view-projection matrix.
pub(super) fn frustum_corners_world(inv_view_proj: Mat4, near_ndc: f32, far_ndc: f32) -> [Vec3; 8] {
    let ndc_corners = [
        Vec4::new(-1.0, -1.0, near_ndc, 1.0),
        Vec4::new(1.0, -1.0, near_ndc, 1.0),
        Vec4::new(-1.0, 1.0, near_ndc, 1.0),
        Vec4::new(1.0, 1.0, near_ndc, 1.0),
        Vec4::new(-1.0, -1.0, far_ndc, 1.0),
        Vec4::new(1.0, -1.0, far_ndc, 1.0),
        Vec4::new(-1.0, 1.0, far_ndc, 1.0),
        Vec4::new(1.0, 1.0, far_ndc, 1.0),
    ];

    let mut world_corners = [Vec3::ZERO; 8];
    for (i, ndc) in ndc_corners.iter().enumerate() {
        let world = inv_view_proj * *ndc;
        world_corners[i] = world.truncate() / world.w;
    }
    world_corners
}

/// Convert a linear depth to an NDC depth value for a perspective projection.
/// Uses the wgpu/Vulkan convention where NDC z is in [0, 1].
pub(super) fn linear_depth_to_ndc(depth: f32, near: f32, far: f32) -> f32 {
    // For an RH perspective with depth [0,1]: z_ndc = far * (1 - near/depth) / (far - near)
    far * (1.0 - near / depth) / (far - near)
}

/// System that runs in `Phase::PreRender` after camera uniforms are uploaded.
/// Computes cascade data from the active camera and primary directional light.
#[allow(clippy::too_many_arguments)]
pub fn prepare_shadows(
    cameras: Query<'_, (&Camera3D, &GlobalTransform3D), Active>,
    directional_lights: Query<'_, (&DirectionalLight3D, &GlobalTransform3D), Active>,
    point_lights: Query<'_, (&PointLight3D, &GlobalTransform3D), Active>,
    spot_lights: Query<'_, (&SpotLight3D, &GlobalTransform3D), Active>,
    config: Option<Res<ShadowConfig>>,
    state: Option<ResMut<ShadowState>>,
    shadow_pipeline: Option<ResMut<ShadowDepthPipelineRes>>,
    gpu: Option<Res<GpuDevice>>,
    buffers: Option<Res<BufferStore>>,
    uploads: Option<ResMut<FrameUploadBatch>>,
    light_buffer: Option<ResMut<LightBuffer3D>>,
) {
    let (
        Some(config),
        Some(mut state),
        Some(mut shadow_pipeline),
        Some(gpu),
        Some(buffers),
        Some(mut uploads),
    ) = (config, state, shadow_pipeline, gpu, buffers, uploads)
    else {
        return;
    };

    state.cascades.clear();
    state.local_shadows.clear();

    let active_camera = cameras
        .iter()
        .filter(|(c, _)| c.enabled)
        .max_by_key(|(c, _)| c.priority);
    let csm_light = directional_lights.iter().find(|(l, _)| l.enabled);
    let atlas_size = config.atlas_size.max(1);

    let cascade_count = if active_camera.is_some() && csm_light.is_some() {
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
    for (light, _) in point_lights.iter() {
        if light.enabled
            && planned_local_slots + POINT_SHADOW_FACE_COUNT <= MAX_LOCAL_SHADOW_SLOTS as u32
        {
            planned_local_slots += POINT_SHADOW_FACE_COUNT;
        }
    }
    for (light, _) in spot_lights.iter() {
        if light.enabled && planned_local_slots < MAX_LOCAL_SHADOW_SLOTS as u32 {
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

    if let (Some((camera, cam_transform)), Some((_, light_transform))) = (active_camera, csm_light)
    {
        let light_dir = (light_transform.rotation * Vec3::Z).normalize();
        state.light_direction = light_dir;

        let near = camera.near();
        let far = camera.far().min(config.max_distance).max(near + 0.001);
        let splits =
            compute_cascade_splits(near, far, shadow_cascade_count, config.cascade_split_lambda);

        let view = camera.view_matrix(cam_transform);
        let proj = camera.projection_matrix();
        let view_proj = proj * view;
        let inv_view_proj = view_proj.inverse();

        for i in 0..shadow_cascade_count as usize {
            let split_near = splits[i];
            let split_far = splits[i + 1];

            let near_ndc = linear_depth_to_ndc(split_near, near, far);
            let far_ndc = linear_depth_to_ndc(split_far, near, far);
            let corners = frustum_corners_world(inv_view_proj, near_ndc, far_ndc);

            let vp = compute_cascade_view_proj(light_dir, &corners);

            // Multiview: each cascade owns a full array layer, so its viewport is
            // the whole layer and its uv_rect is the full [0,1] square. Fallback:
            // each cascade is an atlas tile.
            let (viewport, uv_rect) = if use_cascade_array {
                (
                    [0, 0, cascade_resolution, cascade_resolution],
                    [0.0, 0.0, 1.0, 1.0],
                )
            } else {
                let tile_index = i as u32;
                (
                    shadow_tile_viewport(layout, tile_index),
                    shadow_tile_uv_rect(layout, tile_index),
                )
            };

            state.cascades.push(CascadeData {
                view_proj: vp,
                split_depth: split_far,
                viewport,
                uv_rect,
            });
        }
    }

    let mut gpu_lights = Vec::with_capacity(MAX_LIGHTS_3D);
    let mut assigned_directional_shadow = false;

    for (light, transform) in directional_lights.iter() {
        if !light.enabled {
            continue;
        }
        if gpu_lights.len() >= MAX_LIGHTS_3D {
            break;
        }

        let direction = transform.rotation * Vec3::Z;
        let mut gpu_light = GpuLight3D {
            position_range: [0.0, 0.0, 0.0, 0.0],
            direction_type: [direction.x, direction.y, direction.z, 0.0],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        }
        .without_shadow();

        if !assigned_directional_shadow && cascade_count > 0 {
            gpu_light = gpu_light.with_shadow_slot(0, shadow_cascade_count);
            assigned_directional_shadow = true;
        }

        gpu_lights.push(gpu_light);
    }

    let mut next_local_shadow_slot = 0u32;
    let mut next_point_cube_index = 0u32;
    let mut next_spot_array_index = 0u32;
    // Spot VPs accumulated per multiview window for upload (array path only).
    let mut spot_window_vps: Vec<Vec<Mat4>> = vec![Vec::new(); SPOT_MULTIVIEW_WINDOWS as usize];
    for (light, transform) in point_lights.iter() {
        if !light.enabled {
            continue;
        }
        if gpu_lights.len() >= MAX_LIGHTS_3D {
            break;
        }

        let light_index = gpu_lights.len() as u32;
        let position = transform.position;
        let mut gpu_light = GpuLight3D {
            position_range: [position.x, position.y, position.z, light.range],
            direction_type: [0.0, 0.0, 0.0, 1.0],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        }
        .without_shadow();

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
            gpu_light = gpu_light.with_shadow_slot(slot_start, POINT_SHADOW_FACE_COUNT);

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

        gpu_lights.push(gpu_light);
    }

    for (light, transform) in spot_lights.iter() {
        if !light.enabled {
            continue;
        }
        if gpu_lights.len() >= MAX_LIGHTS_3D {
            break;
        }

        let light_index = gpu_lights.len() as u32;
        let position = transform.position;
        let direction = transform.rotation * Vec3::Z;
        let mut gpu_light = GpuLight3D {
            position_range: [position.x, position.y, position.z, light.range],
            direction_type: [direction.x, direction.y, direction.z, 2.0],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [light.inner_angle.cos(), light.outer_angle.cos(), 0.0, 0.0],
        }
        .without_shadow();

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
            gpu_light = gpu_light.with_shadow_slot(slot_start, 1);

            if use_spot_array {
                // Accumulate this spot's VP into its multiview window (window-local
                // order matches the layer's position within the window).
                let window = (spot_layer / SPOT_MULTIVIEW_VIEWS) as usize;
                spot_window_vps[window].push(spot_vp);
                next_spot_array_index += 1;
            }
        }

        gpu_lights.push(gpu_light);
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

    if let Some(mut light_buffer) = light_buffer {
        light_buffer.upload_lights(&mut uploads, &buffers, &gpu_lights);
    }

    shadow_pipeline.upload_shadow_uniforms(
        &mut uploads,
        &buffers,
        &state,
        &config,
        pipeline::ShadowSamplingPaths {
            cascade_array: use_cascade_array,
            point_cube_array: use_point_cube_array,
            spot_array: use_spot_array,
        },
    );
}

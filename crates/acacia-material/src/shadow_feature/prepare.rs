use super::*;
use acacia_core::engine::ToGlam;
use acacia_light3d::LightBakeMode;

type ProjectedLightQueries<'w> = (
    Query<'w, (Entity, &'static SpotLight3D, &'static WorldTransform3D), Active>,
    Query<'w, (Entity, &'static RectLight, &'static WorldTransform3D), Active>,
    Query<'w, (Entity, &'static DiscLight, &'static WorldTransform3D), Active>,
);

/// Allocate frame-owned shadow slots and prepare local-light projections.
/// Directional cascades are fitted and uploaded by the output preparer.
#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_shadows(
    cameras: Query<'_, (Entity, &Camera3D, &WorldTransform3D), Active>,
    exclusive: Option<Res<'_, ExclusiveCamera3D>>,
    directional_lights: Query<'_, (Entity, &DirectionalLight3D, &WorldTransform3D), Active>,
    point_lights: Query<'_, (Entity, &PointLight3D, &WorldTransform3D), Active>,
    projected_lights: ProjectedLightQueries<'_>,
    config: Option<Res<ShadowConfig>>,
    state: Option<ResMut<ShadowState>>,
    mut shadow_pipeline: Option<ResMut<ShadowDepthPipelineRes>>,
    gpu: Option<Res<GpuDevice>>,
    buffers: Option<Res<BufferStore>>,
    uploads: Option<ResMut<FrameUploadBatch>>,
    local_maps: (
        Option<ResMut<LocalShadowMaps>>,
        Option<ResMut<acacia_gpu::TextureStore>>,
    ),
) {
    let (spot_lights, rect_lights, disc_lights) = projected_lights;
    let Some(mut state) = state else {
        return;
    };
    state.light_slots.clear();
    state.cascades.clear();
    state.local_shadows.clear();
    state.directional_bias = None;
    if let Some(pipeline) = shadow_pipeline.as_deref_mut() {
        pipeline.prepared_frame = None;
    }
    let (Some(config), Some(mut shadow_pipeline), Some(gpu), Some(buffers), Some(mut uploads)) =
        (config, shadow_pipeline, gpu, buffers, uploads)
    else {
        return;
    };
    let (Some(mut maps), Some(mut textures)) = local_maps else {
        return;
    };

    let has_camera = cameras
        .iter()
        .any(|(entity, _, _)| ExclusiveCamera3D::admits(exclusive.as_deref(), entity));
    let csm_light = directional_lights
        .iter()
        .filter(|(_, light, _)| light.bake_mode() != LightBakeMode::Baked)
        .take(MAX_LIGHTS_3D)
        .enumerate()
        .find(|(_, (_, light, _))| light.casts_shadows());
    let atlas_size = config.atlas_size.max(1);
    let cascade_count = if has_camera && csm_light.is_some() {
        config.cascade_count.clamp(1, MAX_CASCADES as u32)
    } else {
        0
    };
    let atlas_cascade_count = cascade_count.min(atlas_size);
    let use_cascade_array = cascade_count > 0 && supports_multiview_views(&gpu, cascade_count);
    let shadow_cascade_count = if use_cascade_array {
        cascade_count
    } else {
        atlas_cascade_count
    };
    let layout = compute_shadow_atlas_layout(atlas_size, atlas_cascade_count.max(1));
    let cascade_resolution = cascade_array_resolution(&config, shadow_cascade_count.max(1));
    let point_resolution = point_cube_resolution(&config);
    let spot_resolution = spot_array_resolution(&config);

    if let Some((_, (_, light, transform))) = csm_light {
        state.light_direction = (transform.rotation().to_glam() * Vec3::Z).normalize();
        state.directional_bias = light.shadow_bias();
    }
    if cascade_count > 0
        && let Some((light_index, (sun, _, _))) = csm_light
    {
        state.light_slots.push(LightShadowSlots {
            light: sun,
            light_index: light_index as u32,
            start: 0,
            count: shadow_cascade_count,
        });
    }

    // Keep slot indices aligned with prepare_lights' directional/point/spot/rect/disc order.
    // Point, rect, and disc lights share MAX_POINT_SHADOWS (8) cubes in shadow_point_cubes;
    // spot lights own MAX_SPOT_SHADOWS (16) layers in shadow_spot_array.
    let mut light_count = directional_lights
        .iter()
        .filter(|(_, light, _)| light.bake_mode() != LightBakeMode::Baked)
        .count()
        .min(MAX_LIGHTS_3D);
    let mut next_slot = 0;
    let mut next_cube = 0;
    for (entity, light, transform) in point_lights.iter() {
        if light.bake_mode() == LightBakeMode::Baked {
            continue;
        }
        if light_count >= MAX_LIGHTS_3D {
            break;
        }
        let light_index = light_count as u32;
        light_count += 1;
        if !light.casts_shadows()
            || next_cube >= MAX_POINT_SHADOWS
            || next_slot + POINT_SHADOW_FACE_COUNT > MAX_LOCAL_SHADOW_SLOTS as u32
        {
            continue;
        }
        for face_index in 0..POINT_SHADOW_FACE_COUNT {
            state.local_shadows.push(LocalShadowData {
                view_proj: compute_point_cube_face_view_proj(transform.position().to_glam(), face_index, light.range()),
                world_position: transform.position().to_glam(),
                viewport: [0, 0, point_resolution, point_resolution],
                uv_rect: [next_cube as f32, 0.0, 0.0, 0.0],
                light_index,
                face_index,
                kind: LocalShadowKind::PointFace,
                point_cube_index: next_cube,
                spot_array_index: 0,
                bias: light.shadow_bias(),
            });
        }
        state.light_slots.push(LightShadowSlots {
            light: entity,
            light_index,
            start: next_slot,
            count: POINT_SHADOW_FACE_COUNT,
        });
        shadow_pipeline.upload_point_cube_view_projections(
            &mut uploads,
            &buffers,
            next_cube,
            transform.position().to_glam(),
            light.range(),
            [true; POINT_SHADOW_FACE_COUNT as usize],
        );
        next_slot += POINT_SHADOW_FACE_COUNT;
        next_cube += 1;
    }

    let mut next_spot = 0;
    let mut spot_window_vps = vec![Vec::new(); SPOT_MULTIVIEW_WINDOWS as usize];
    for (entity, light, transform) in spot_lights.iter() {
        if light.bake_mode() == LightBakeMode::Baked {
            continue;
        }
        if light_count >= MAX_LIGHTS_3D {
            break;
        }
        let light_index = light_count as u32;
        light_count += 1;
        if !light.casts_shadows() || next_spot >= MAX_SPOT_SHADOWS || next_slot >= MAX_LOCAL_SHADOW_SLOTS as u32 {
            continue;
        }
        let view_proj = compute_spot_light_view_proj(
            transform.position().to_glam(),
            transform.rotation().to_glam() * Vec3::Z,
            light.outer_angle(),
            light.range(),
        );
        state.local_shadows.push(LocalShadowData {
            view_proj,
            world_position: transform.position().to_glam(),
            viewport: [0, 0, spot_resolution, spot_resolution],
            uv_rect: [next_spot as f32, 0.0, 0.0, 0.0],
            light_index,
            face_index: 0,
            kind: LocalShadowKind::Spot,
            point_cube_index: 0,
            spot_array_index: next_spot,
            bias: light.shadow_bias(),
        });
        state.light_slots.push(LightShadowSlots {
            light: entity,
            light_index,
            start: next_slot,
            count: 1,
        });
        spot_window_vps[(next_spot / SPOT_MULTIVIEW_VIEWS) as usize].push(view_proj);
        next_slot += 1;
        next_spot += 1;
    }

    let area_lights = rect_lights
        .iter()
        .filter(|(_, light, _)| light.bake_mode() != LightBakeMode::Baked)
        .map(|(entity, light, transform)| {
            (
                entity,
                transform,
                light.casts_shadows(),
                light.range(),
                light.shadow_bias(),
            )
        })
        .chain(
            disc_lights
                .iter()
                .filter(|(_, light, _)| light.bake_mode() != LightBakeMode::Baked)
                .map(|(entity, light, transform)| {
                    (
                        entity,
                        transform,
                        light.casts_shadows(),
                        light.range(),
                        light.shadow_bias(),
                    )
                }),
        );
    for (entity, transform, casts_shadows, range, bias) in area_lights {
        if light_count >= MAX_LIGHTS_3D {
            break;
        }
        let light_index = light_count as u32;
        light_count += 1;
        if !casts_shadows || next_cube >= MAX_POINT_SHADOWS {
            continue;
        }
        let active_faces = area_light_active_cube_faces(transform.rotation().to_glam() * Vec3::Z);
        let active_count = active_faces.iter().filter(|&&active| active).count() as u32;
        if active_count == 0 || next_slot + active_count > MAX_LOCAL_SHADOW_SLOTS as u32 {
            continue;
        }
        for (face, &is_active) in active_faces.iter().enumerate() {
            if !is_active {
                continue;
            }
            let face_index = face as u32;
            state.local_shadows.push(LocalShadowData {
                view_proj: compute_point_cube_face_view_proj(transform.position().to_glam(), face_index, range),
                world_position: transform.position().to_glam(),
                viewport: [0, 0, point_resolution, point_resolution],
                uv_rect: [next_cube as f32, 0.0, 0.0, 0.0],
                light_index,
                face_index,
                kind: LocalShadowKind::PointFace,
                point_cube_index: next_cube,
                spot_array_index: 0,
                bias,
            });
        }
        state.light_slots.push(LightShadowSlots {
            light: entity,
            light_index,
            start: next_slot,
            count: active_count,
        });
        shadow_pipeline.upload_point_cube_view_projections(
            &mut uploads,
            &buffers,
            next_cube,
            transform.position().to_glam(),
            range,
            active_faces,
        );
        next_slot += active_count;
        next_cube += 1;
    }
    for (window, vps) in spot_window_vps.iter().enumerate() {
        if !vps.is_empty() {
            shadow_pipeline.upload_spot_view_projections(&mut uploads, &buffers, window as u32, vps);
        }
    }
    if !state.local_shadows.is_empty() {
        maps.ensure(&gpu, &mut textures, &config);
    }
    shadow_pipeline.prepared_frame = Some(super::output::ShadowFrameSetup {
        cascade_count: shadow_cascade_count,
        cascade_resolution,
        layout,
        cascade_array: use_cascade_array,
    });
}

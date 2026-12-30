use super::*;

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
        state.light_direction = (transform.rotation() * Vec3::Z).normalize();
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
    let mut light_count = directional_lights.iter().count().min(MAX_LIGHTS_3D);
    let mut next_slot = 0;
    let mut next_cube = 0;
    for (entity, light, transform) in point_lights.iter() {
        if light_count >= MAX_LIGHTS_3D {
            break;
        }
        let light_index = light_count as u32;
        light_count += 1;
        if !light.casts_shadows() || next_cube >= MAX_POINT_SHADOWS {
            continue;
        }
        for face_index in 0..POINT_SHADOW_FACE_COUNT {
            state.local_shadows.push(LocalShadowData {
                view_proj: compute_point_cube_face_view_proj(transform.position(), face_index, light.range()),
                world_position: transform.position(),
                viewport: [0, 0, point_resolution, point_resolution],
                uv_rect: [0.0; 4],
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
            transform.position(),
            light.range(),
        );
        next_slot += POINT_SHADOW_FACE_COUNT;
        next_cube += 1;
    }

    let mut next_spot = 0;
    let mut spot_window_vps = vec![Vec::new(); SPOT_MULTIVIEW_WINDOWS as usize];
    // One projected area map covers the cone containing 99% of a
    // Lambertian emitter's flux: sin²(half_angle) = 0.99. Emission and
    // range remain physical; shadow samples outside this cone are unmapped.
    let area_outer_angle = acacia_light3d::shadow::AREA_SHADOW_TAN_HALF_ANGLE_SQUARED.sqrt().atan();
    let projected_lights = spot_lights
        .iter()
        .map(|(entity, light, transform)| {
            (
                entity,
                transform,
                light.casts_shadows(),
                light.range(),
                light.outer_angle(),
                LocalShadowKind::Spot,
                light.shadow_bias(),
            )
        })
        .chain(rect_lights.iter().map(|(entity, light, transform)| {
            (
                entity,
                transform,
                light.casts_shadows(),
                light.range(),
                area_outer_angle,
                LocalShadowKind::Area,
                light.shadow_bias(),
            )
        }))
        .chain(disc_lights.iter().map(|(entity, light, transform)| {
            (
                entity,
                transform,
                light.casts_shadows(),
                light.range(),
                area_outer_angle,
                LocalShadowKind::Area,
                light.shadow_bias(),
            )
        }));
    for (entity, transform, casts_shadows, range, outer_angle, kind, bias) in projected_lights {
        if light_count >= MAX_LIGHTS_3D {
            break;
        }
        let light_index = light_count as u32;
        light_count += 1;
        if !casts_shadows || next_spot >= MAX_SPOT_SHADOWS || next_slot >= MAX_LOCAL_SHADOW_SLOTS as u32 {
            continue;
        }
        let view_proj =
            compute_spot_light_view_proj(transform.position(), transform.rotation() * Vec3::Z, outer_angle, range);
        state.local_shadows.push(LocalShadowData {
            view_proj,
            world_position: transform.position(),
            viewport: [0, 0, spot_resolution, spot_resolution],
            uv_rect: [next_spot as f32, 0.0, 0.0, 0.0],
            light_index,
            face_index: 0,
            kind,
            point_cube_index: 0,
            spot_array_index: next_spot,
            bias,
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

use super::*;
use crate::atmosphere_luts::GpuSkyLight;
use acacia_core::Color;
use acacia_core::engine::EntityBits;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_render::{CameraSourceKind, ViewHistoryStore, ViewKey, ViewShape, ViewTarget};

fn frame(index: u64) -> CloudFrame {
    let physical = GpuClouds {
        layer: [1000.0, 2000.0, 1.0, 0.5],
        optics: [0.001, 0.9, 100_000.0, 64.0],
        offset: [0.0, 0.0, 0.0, 1.0],
        lights: [GpuSkyLight::new(Vec3::Y, Vec3::ONE); 2],
    };
    CloudFrame {
        compatibility: CloudCompatibility::new(
            physical,
            GpuTextureId::PLACEHOLDER,
            CloudSkyKey::Captured(SkyKey::Black),
            Vec2::new(16.0, -8.0),
            CloudQuality::Medium,
        ),
        target: acacia_material::PipelineTarget::of(&acacia_render::RenderTargetSettings::default()),
        frame_index: index,
        phase: index,
        size: (64, 64),
        view_projection: Mat4::IDENTITY,
        rays: None,
        time: index as f64 * 0.125,
        delta: 0.125,
        pre_exposure: 1.0,
    }
}

#[test]
fn wind_wrap_and_exposure_do_not_change_physical_compatibility() {
    let mut previous = frame(1);
    let mut current = frame(2);
    previous.time = 6250.0 - 0.0625;
    current.time = previous.time + 0.125;
    let mut previous_params = previous.compatibility.physical;
    previous_params.offset = [99_999.0, 0.0, 50_000.0, 1.0];
    let mut current_params = current.compatibility.physical;
    current_params.offset = [1.0, 0.0, 49_999.0, 1.0];
    previous.compatibility = CloudCompatibility::new(
        previous_params,
        previous.compatibility.weather,
        previous.compatibility.sky,
        previous.compatibility.wind,
        CloudQuality::Medium,
    );
    current.compatibility = CloudCompatibility::new(
        current_params,
        current.compatibility.weather,
        current.compatibility.sky,
        current.compatibility.wind,
        CloudQuality::Medium,
    );
    current.pre_exposure = 8.0;
    previous.pre_exposure = 2.0;
    let reprojection = current.reproject_from(&previous).unwrap();
    assert_eq!(reprojection.exposure_ratio, 4.0);
    assert_eq!(reprojection.wind_delta, Vec3::new(2.0, 0.0, -1.0));
    assert_eq!(current.compatibility, previous.compatibility);
}

#[test]
fn medium_to_high_invalidates_even_though_their_extents_match() {
    let previous = frame(1);
    let mut current = frame(2);
    assert_eq!(
        acacia_render3d::engine::cloud_quality_resolution_scale(CloudQuality::Medium),
        acacia_render3d::engine::cloud_quality_resolution_scale(CloudQuality::High)
    );
    assert!(current.reproject_from(&previous).is_some());
    current.compatibility.quality = CloudQuality::High;
    assert!(current.reproject_from(&previous).is_none());
    assert_eq!(current.frame_index, 2, "only cloud history resets, not the camera view");
}

#[test]
fn physical_light_medium_sky_and_wind_edits_invalidate_cloud_history() {
    let previous = frame(1);
    let mut edits = [frame(2); 4];
    edits[0].compatibility.physical.layer[2] = 0.5;
    edits[1].compatibility.physical.lights[0] = GpuSkyLight::new(Vec3::X, Vec3::splat(2.0));
    edits[2].compatibility.sky = CloudSkyKey::External(2);
    edits[3].compatibility.wind.x += 1.0;
    assert!(frame(2).reproject_from(&previous).is_some());
    for edited in edits {
        assert!(edited.reproject_from(&previous).is_none());
    }
}

#[test]
fn gaps_seeks_resize_and_invalid_projection_or_exposure_reject_history() {
    let previous = frame(1);
    let mut edits = [frame(2); 7];
    edits[0].frame_index += 1;
    edits[1].time += 10.0;
    edits[2].time = previous.time - 0.125;
    edits[3].size.0 += 1;
    edits[4].view_projection = Mat4::ZERO;
    edits[5].pre_exposure = 0.0;
    edits[6].pre_exposure = f32::NAN;
    for edited in edits {
        assert!(edited.reproject_from(&previous).is_none());
    }
    let mut render_only = frame(2);
    render_only.time = previous.time;
    assert_eq!(render_only.reproject_from(&previous).unwrap().wind_delta, Vec3::ZERO);
}

#[test]
fn all_four_actual_kept_fields_are_required_and_a_cut_releases_them() {
    let mut store = ViewHistoryStore::default();
    let mut pool = acacia_gpu::TexturePool::new();
    let camera = acacia_core::Entity::new(1, 1);
    let key = ViewKey {
        camera: Some(camera),
        kind: Some(CameraSourceKind::Camera3D),
        target: ViewTarget::Texture(1),
    };
    let shape = ViewShape {
        render_size: (32, 32),
        output_size: (64, 64),
        renderer: None,
    };
    let bootstrap = store.begin(key, shape, Some(Mat4::IDENTITY), &mut pool);
    assert!(retained_fields(&bootstrap).is_none());
    bootstrap.state().get_or_default::<CloudHistory>();
    let fields = || {
        FIELDS
            .iter()
            .map(|name| ((*name).to_owned(), GpuTextureId::PLACEHOLDER))
            .collect()
    };
    store.keep(key, fields(), &mut pool);
    store.end_frame(&mut pool);
    let complete = store.begin(key, shape, Some(Mat4::IDENTITY), &mut pool);
    assert!(complete.is_valid());
    assert!(complete.state().get::<CloudHistory>().is_some());
    assert_eq!(retained_fields(&complete), Some([GpuTextureId::PLACEHOLDER; 4]));
    store.keep(
        key,
        FIELDS[..3]
            .iter()
            .map(|name| ((*name).to_owned(), GpuTextureId::PLACEHOLDER))
            .collect(),
        &mut pool,
    );
    store.end_frame(&mut pool);
    assert!(retained_fields(&store.begin(key, shape, Some(Mat4::IDENTITY), &mut pool)).is_none());
    store.keep(key, fields(), &mut pool);
    store.end_frame(&mut pool);
    store.cut_camera(camera);
    let cut = store.begin(key, shape, Some(Mat4::IDENTITY), &mut pool);
    assert!(!cut.is_valid());
    assert!(retained_fields(&cut).is_none());
    assert!(cut.state().get::<CloudHistory>().is_none());
}

#[test]
fn changed_sample_count_or_attachment_formats_reject_history_at_the_same_extent() {
    let previous = frame(1);
    let mut edits = [frame(2); 3];
    edits[0].target.sample_count = 4;
    edits[1].target.hdr_format = acacia_rhi::TextureFormat::Rgba32Float;
    edits[2].target.depth_format = if previous.target.depth_format == acacia_rhi::TextureFormat::Depth32Float {
        acacia_rhi::TextureFormat::Depth24PlusStencil8
    } else {
        acacia_rhi::TextureFormat::Depth32Float
    };
    assert!(frame(2).reproject_from(&previous).is_some());
    for edited in edits {
        assert_eq!(edited.size, previous.size);
        assert!(edited.reproject_from(&previous).is_none());
    }
}

#[test]
fn failed_cloud_attempts_never_admit_reused_kept_handles_or_late_records() {
    let mut store = ViewHistoryStore::default();
    let mut pool = acacia_gpu::TexturePool::new();
    let key = ViewKey {
        camera: Some(acacia_core::Entity::new(1, 1)),
        kind: Some(CameraSourceKind::Camera3D),
        target: ViewTarget::Texture(1),
    };
    let shape = ViewShape {
        render_size: (32, 32),
        output_size: (64, 64),
        renderer: None,
    };
    store.begin(key, shape, Some(Mat4::IDENTITY), &mut pool);
    let fields = [GpuTextureId::PLACEHOLDER; 4];
    store.keep(
        key,
        FIELDS
            .into_iter()
            .zip(fields)
            .map(|(name, handle)| (name.to_owned(), handle))
            .collect(),
        &mut pool,
    );
    store.end_frame(&mut pool);
    let retained = store.begin(key, shape, Some(Mat4::IDENTITY), &mut pool);
    assert!(retained.is_valid());
    let previous = frame(0);
    let current = frame(1);
    let mut state = CloudHistoryState::default();
    let success = Arc::new(CloudAttempt::default());
    state.begin(&success);
    success.finish(CloudStage::March, &Ok::<(), GpuError>(()));
    success.finish(CloudStage::Resolve, &Ok::<_, GpuError>(fields));
    assert!(state.record(previous, fields, &success));
    assert!(
        state.previous(&retained, &current).is_none(),
        "resolve alone cannot publish before composition"
    );
    success.finish(CloudStage::Composite, &Ok::<(), GpuError>(()));
    assert!(
        state.previous(&retained, &current).is_some(),
        "positive control needs actual four kept fields and all stages"
    );
    for failed_stage in [CloudStage::March, CloudStage::Resolve, CloudStage::Composite] {
        let attempt = Arc::new(CloudAttempt::default());
        state.begin(&attempt);
        assert!(
            state.previous(&retained, &current).is_none(),
            "begin must close the prior successful record even with pooled-handle reuse"
        );
        let result = |stage| {
            if matches!(
                (stage, failed_stage),
                (CloudStage::March, CloudStage::March)
                    | (CloudStage::Resolve, CloudStage::Resolve)
                    | (CloudStage::Composite, CloudStage::Composite)
            ) {
                Err(GpuError::Command("controlled local cloud encoding error".into()))
            } else {
                Ok(())
            }
        };
        attempt.finish(CloudStage::March, &result(CloudStage::March));
        attempt.finish(CloudStage::Resolve, &result(CloudStage::Resolve));
        assert_eq!(
            state.record(previous, fields, &attempt),
            matches!(failed_stage, CloudStage::Composite)
        );
        attempt.finish(CloudStage::Composite, &result(CloudStage::Composite));
        assert!(
            state.previous(&retained, &current).is_none(),
            "a caught stage error must block the actual record/previous transition"
        );
        assert!(!state.record(previous, fields, &success));
        assert!(
            state.previous(&retained, &current).is_none(),
            "a late old callback cannot replace the current attempt"
        );
    }
    let fresh = Arc::new(CloudAttempt::default());
    state.begin(&fresh);
    fresh.finish(CloudStage::March, &Ok::<(), GpuError>(()));
    fresh.finish(CloudStage::Resolve, &Ok::<_, GpuError>(fields));
    assert!(state.record(previous, fields, &fresh));
    fresh.finish(CloudStage::Composite, &Ok::<(), GpuError>(()));
    assert!(
        state.previous(&retained, &current).is_some(),
        "a successful new attempt must recover after failures with the same kept handles"
    );
}

#[test]
fn frozen_cloud_time_converges_despite_a_stale_positive_simulation_delta() {
    let mut previous = frame(100);
    previous.time = 5.0;
    let mut current = frame(101);
    current.phase = 64;
    current.time = 5.0;
    current.delta = 5.0;
    assert_eq!(current.reproject_from(&previous).unwrap().wind_delta, Vec3::ZERO);
    assert_eq!(current.remaining_frames(32), 0);
    assert!(!current.requests_animation_frame(Some(previous.time)));
    let convergence = acacia_render::RenderConvergence::default();
    convergence.request_frames(current.remaining_frames(32));
    assert!(convergence.is_converged());
    current.time = 10.0;
    assert_eq!(current.remaining_frames(32), 0);
    assert!(current.requests_animation_frame(Some(previous.time)));
    convergence.request_animation_frame();
    assert_eq!(convergence.finite_remaining_frames(), 0);
    assert!(!convergence.is_converged());
    current.phase = 0;
    assert_eq!(current.remaining_frames(32), 64);
    assert!(!current.requests_animation_frame(None));
}

#[test]
fn cloud_sampling_uses_the_actual_raw_extent_for_odd_outputs() {
    let (phases, jitter, checkerboard) = crate::cloud_render::temporal::sampling((1, 1), (3, 3), 1);
    assert_eq!(phases, 72);
    assert_eq!(jitter, acacia_render::jitter::jitter_pixels(0, 72));
    assert_eq!(checkerboard, 0);
    assert_eq!(
        crate::cloud_render::temporal::sampling((7, 4), (20, 12), 0),
        (72, Vec2::ZERO, 0)
    );
    assert_eq!(
        crate::cloud_render::temporal::sampling((3, 3), (3, 3), 0),
        (8, Vec2::ZERO, 0)
    );

    for (jitter, extent, expected) in [
        (0.0, 12, 0),
        (-0.0, 12, 0),
        (0.5, 12, 6),
        (-0.5, 13, 7),
        (0.125, 20, 3),
        (-0.125, 20, 3),
        (f32::from_bits(0.25_f32.to_bits() - 1), 4, 1),
        (f32::from_bits(0.25_f32.to_bits() + 1), 4, 2),
        (f32::from_bits(1), 16_384, 1),
        (0.5, 65_535, 32_768),
    ] {
        assert_eq!(crate::cloud_render::temporal::depth_jitter(jitter, extent), expected);
    }
}

#[test]
fn high_cloud_schedule_covers_all_phases_without_stale_checker_owners() {
    use crate::cloud_render::temporal::sampling;

    for (raw, output) in [
        ((3, 3), (3, 3)),
        ((8, 4), (16, 8)),
        ((8, 4), (17, 8)),
        ((1, 1), (3, 3)),
        ((7, 4), (20, 12)),
    ] {
        let (phases, zero, first_owner) = sampling(raw, output, 0);
        assert_eq!((zero, first_owner), (Vec2::ZERO, 0));
        let period = u64::from(phases);
        let starts = (1..=period * 2).chain([period * 5 + period / 2, 1_000_003]);
        for start in starts {
            let mut seen = vec![[0u8; 2]; phases as usize];
            let mut previous_owner = None;
            let mut run = 0;
            for frame in start..start + period * 2 {
                let (actual_period, jitter, owner) = sampling(raw, output, frame);
                assert_eq!(actual_period, phases);
                assert_eq!(jitter, acacia_render::jitter::jitter_pixels(frame - 1, phases));
                run = if previous_owner == Some(owner) { run + 1 } else { 1 };
                assert!(
                    run <= 2,
                    "each checker owner must refresh within three frames: raw={raw:?}, output={output:?}, frame={frame}"
                );
                previous_owner = Some(owner);
                let phase = ((frame - 1) % period) as usize;
                seen[phase][owner as usize] += 1;
            }
            assert!(
                seen.iter().all(|counts| *counts == [1, 1]),
                "each raw checker owner must see every canonical jitter phase once over any two periods: raw={raw:?}, output={output:?}, start={start}, seen={seen:?}"
            );
        }
    }
}

#[test]
fn stationary_background_requires_actual_identical_rays_and_unchanged_field() {
    use bytemuck::Zeroable;
    let mut camera = acacia_material::CameraUniforms::zeroed();
    assert!(
        CloudRayKey::new(&camera).is_none(),
        "zero camera has no valid ray identity"
    );
    let identity = Mat4::IDENTITY.to_cols_array_2d();
    camera.view = identity;
    camera.proj = identity;
    camera.view_proj = identity;
    camera.inv_view_proj = identity;
    camera.near = 1.0;
    camera.far = 100.0;
    let mut previous = frame(1);
    previous.rays = CloudRayKey::new(&camera);
    let mut current = frame(2);
    current.time = previous.time;
    current.rays = previous.rays;
    assert!(current.reproject_from(&previous).unwrap().stationary_background);
    current.pre_exposure = 8.0;
    camera.frame_index = 2;
    camera.pre_exposure = 8.0;
    current.rays = CloudRayKey::new(&camera);
    assert!(current.reproject_from(&previous).unwrap().stationary_background);
    assert_eq!(current.reproject_from(&previous).unwrap().exposure_ratio, 8.0);
    camera.near = 2.0;
    camera.camera_position[1] = 1.0;
    current.rays = CloudRayKey::new(&camera);
    assert_eq!(current.view_projection, previous.view_projection);
    assert!(!current.reproject_from(&previous).unwrap().stationary_background);
    current.rays = previous.rays;
    current.time += f64::from(current.delta);
    assert!(!current.reproject_from(&previous).unwrap().stationary_background);
    previous.compatibility.wind = Vec2::ZERO;
    current.compatibility.wind = Vec2::ZERO;
    assert!(current.reproject_from(&previous).unwrap().stationary_background);
    previous.compatibility.wind = Vec2::ONE;
    current.compatibility.wind = Vec2::ONE;
    previous.time = 0.0;
    current.time = f64::MIN_POSITIVE;
    current.delta = 0.0;
    assert_eq!(current.reproject_from(&previous).unwrap().wind_delta, Vec3::ZERO);
    assert!(
        !current.reproject_from(&previous).unwrap().stationary_background,
        "underflowed displacement cannot establish an unchanged physical field"
    );
    current.time = previous.time;
    current.rays = None;
    assert!(!current.reproject_from(&previous).unwrap().stationary_background);
    camera.proj[0][0] = f32::NAN;
    assert!(CloudRayKey::new(&camera).is_none());
}

#[test]
fn parallel_background_plane_certifies_the_entire_longitudinal_family() {
    use bytemuck::Zeroable;
    use glam::camera::rh::{proj::directx::orthographic, view::look_to_mat4};
    let mut camera = acacia_material::CameraUniforms::zeroed();
    let view = look_to_mat4(Vec3::new(16_777_216.0, 0.0, 0.0), Vec3::Y, Vec3::Z);
    let projection = orthographic(-4.0, 4.0, -4.0, 4.0, 1.0, 100.0);
    camera.view = view.to_cols_array_2d();
    camera.proj = projection.to_cols_array_2d();
    camera.view_proj = (projection * view).to_cols_array_2d();
    camera.inv_view_proj = (projection * view).inverse().to_cols_array_2d();
    camera.near = 1.0;
    camera.far = 100.0;
    let old = CloudRayKey::new(&camera).unwrap();
    camera.inv_view_proj[3][0] += 2.0;
    let translated = CloudRayKey::new(&camera).unwrap();
    // Lateral f32 rays need not translate equally: only the whole family's
    // unchanged Y domain is certified; the existing footprint still applies.
    assert_eq!(translated.parallel_axis(&old, Vec2::new(1234.5, -73.125)), Some(1));
    assert_eq!(
        old.inverse().to_cols_array_2d(),
        (projection * view).inverse().to_cols_array_2d()
    );
    let mut changed = camera;
    changed.inv_view_proj[0][1] = 0.000001;
    assert!(
        CloudRayKey::new(&changed)
            .unwrap()
            .parallel_axis(&old, Vec2::ONE)
            .is_none()
    );
    changed = camera;
    changed.inv_view_proj[3][1] += 1.0;
    assert!(
        CloudRayKey::new(&changed)
            .unwrap()
            .parallel_axis(&old, Vec2::ONE)
            .is_none()
    );
    changed = camera;
    changed.inv_view_proj[0][3] = 0.000001;
    assert!(
        CloudRayKey::new(&changed)
            .unwrap()
            .parallel_axis(&old, Vec2::ONE)
            .is_none()
    );
    changed = camera;
    changed.near += 1.0;
    assert!(
        CloudRayKey::new(&changed)
            .unwrap()
            .parallel_axis(&old, Vec2::ONE)
            .is_none()
    );
    changed = camera;
    changed.proj[0][3] = 0.000001;
    assert!(
        CloudRayKey::new(&changed)
            .unwrap()
            .parallel_axis(&old, Vec2::ONE)
            .is_none()
    );
    changed = camera;
    let perspective = glam::camera::rh::proj::directx::perspective(1.0, 1.0, 1.0, 100.0);
    changed.proj = perspective.to_cols_array_2d();
    changed.view_proj = (perspective * view).to_cols_array_2d();
    changed.inv_view_proj = (perspective * view).inverse().to_cols_array_2d();
    let perspective = CloudRayKey::new(&changed).unwrap();
    assert!(perspective.parallel_axis(&perspective, Vec2::ZERO).is_none());
    let mut identity = acacia_material::CameraUniforms::zeroed();
    identity.view = Mat4::IDENTITY.to_cols_array_2d();
    identity.proj = identity.view;
    identity.view_proj = identity.view;
    identity.inv_view_proj = identity.view;
    identity.near = 1.0;
    identity.far = 100.0;
    let identity = CloudRayKey::new(&identity).unwrap();
    assert_eq!(identity.parallel_axis(&identity, Vec2::ZERO), Some(2));
    assert!(
        identity
            .parallel_axis(&identity, Vec2::new(0.0, f32::MIN_POSITIVE))
            .is_none()
    );
    let mut previous = frame(1);
    let mut current = frame(2);
    previous.rays = Some(old);
    current.rays = Some(translated);
    previous.view_projection = Mat4::from_cols_array_2d(&camera.view_proj);
    current.view_projection = previous.view_projection;
    previous.compatibility.wind = Vec2::new(1234.5, -73.125);
    current.compatibility.wind = previous.compatibility.wind;
    previous.time = 0.0;
    current.time = 0.125;
    current.delta = 0.125;
    assert_eq!(current.reproject_from(&previous).unwrap().parallel_axis, Some(1));
    assert_eq!(
        current.reproject_from(&previous).unwrap().previous_inverse,
        old.inverse()
    );
    current.compatibility.physical.optics[2] += 1.0;
    assert!(current.reproject_from(&previous).is_none());
}

#[test]
fn negative_delta_and_underflow_exposure_reject_history_and_large_time_tolerance_scales() {
    let previous = frame(1);
    let mut negative_delta = frame(2);
    negative_delta.time = previous.time;
    negative_delta.delta = -0.1;
    assert!(negative_delta.reproject_from(&previous).is_none());

    let mut large_prev = frame(1);
    large_prev.time = 1.0e11;
    let mut large_curr = frame(2);
    large_curr.time = 1.0e11 + 1.0;
    large_curr.delta = 1.0 + 3.0e-5;
    assert!(large_curr.reproject_from(&large_prev).is_some());

    let mut huge_prev = frame(1);
    huge_prev.pre_exposure = f32::MAX;
    let mut tiny_curr = frame(2);
    tiny_curr.pre_exposure = f32::MIN_POSITIVE;
    assert!(tiny_curr.reproject_from(&huge_prev).is_none());
}

#[test]
fn gpu_clouds_for_scene_samples_sun_transmittance_at_mid_cloud_altitude() {
    use acacia_ecs::WorldTransform3D;
    use acacia_light3d::{AtmosphereLight, DirectionalLight3D};
    use glam::Quat;

    let mut world = acacia_ecs::World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<DirectionalLight3D>("DirectionalLight3D");
    let light_entity = world.spawn();
    let sun_dir = Vec3::new(0.0, 0.05, 1.0).normalize();
    world.add_component(
        light_entity,
        DirectionalLight3D::default()
            .with_atmosphere_light(AtmosphereLight::Primary)
            .with_color(Color::new(1.0, 0.9, 0.8, 1.0))
            .unwrap()
            .with_intensity(100.0)
            .unwrap(),
    );
    world.add_component(
        light_entity,
        acacia_ecs::Transform3D::identity()
            .with_local_rotation(Quat::from_rotation_arc(Vec3::Z, -sun_dir).to_script())
            .to_world(),
    );

    let atmosphere = crate::Atmosphere::default();
    let clouds = crate::VolumetricClouds {
        bottom_altitude: 0.0,
        thickness: 4000.0,
        ..Default::default()
    };
    let gpu_clouds = GpuClouds::for_scene(&world, &clouds, Some(&atmosphere), 1.0);
    let mid_radius = atmosphere.planet_radius + 2.0;
    let expected_transmittance = atmosphere
        .medium()
        .transmittance_to_top(mid_radius, gpu_clouds.lights[0].direction().y);
    let sun_light = Color::new(1.0, 0.9, 0.8, 1.0).to_linear().to_glam().truncate();
    let expected_illuminance = sun_light * 100.0 * expected_transmittance.to_glam();
    assert!(
        gpu_clouds.lights[0]
            .illuminance()
            .abs_diff_eq(expected_illuminance, 1e-5),
        "got {:?}, expected {expected_illuminance:?}",
        gpu_clouds.lights[0].illuminance()
    );
}

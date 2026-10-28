use super::*;
use acacia_gpu::TexturePool;
use acacia_render::PlannedRenderView;
use glam::{Mat4, Quat, Vec2};

fn fixture(gpu: &GpuDevice) -> (acacia_app::App, Entity, Entity, crate::VolumetricClouds) {
    let (mut app, camera, cloud, component) = crate::gpu_tests::clouds::fixture(gpu);
    let mut pipeline = acacia_render::RenderPipeline::new();
    pipeline.add_feature(Box::new(acacia_material::SkyFeature::default()));
    app.world.insert_resource(pipeline);
    (app, camera, cloud, component)
}

fn receiver(camera: Entity) -> PlannedRenderView {
    PlannedRenderView {
        camera_entity: Some(camera),
        inverse_view_projection: Mat4::from_scale_rotation_translation(
            Vec3::new(1000.0, 2000.0, 1000.0),
            Quat::IDENTITY,
            Vec3::new(0.0, 1500.0, 0.0),
        ),
        clip_margin: Vec2::ZERO,
        zones: None,
        environment_effects: EnvironmentEffects::CLOUDS,
        capture: false,
    }
}

fn reference(position: Vec3, direction: Vec3) -> f32 {
    let (bottom, thickness, range) = (1000.0, 2000.0, 100000.0);
    let interval = if direction.y.abs() < 1.0e-6 {
        if position.y > bottom && position.y < bottom + thickness {
            (0.0, range)
        } else {
            (0.0, 0.0)
        }
    } else {
        let first = (bottom - position.y) / direction.y;
        let last = (bottom + thickness - position.y) / direction.y;
        let start = first.min(last).max(0.0);
        (start, first.max(last).min(range).max(start))
    };
    let step = (interval.1 - interval.0) / 8.0;
    let smooth = |value: f32| {
        let t = value.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let density: f32 = (0..8)
        .map(|index| {
            let height = (position.y + direction.y * (interval.0 + (index as f32 + 0.5) * step)
                - bottom)
                / thickness;
            if height <= 0.0 || height >= 1.0 {
                0.0
            } else {
                smooth(height / 0.1) * (1.0 - smooth((height - 0.65) / 0.35))
            }
        })
        .sum();
    (-0.001 * density * step).exp()
}

fn qualify(gpu: &GpuDevice) {
    let (mut app, camera, cloud, mut component) = fixture(gpu);
    component.cast_shadows = true;
    component.extinction = 0.001;
    app.world.insert(cloud, component);
    app.world
        .insert_resource(FrameRenderViews(vec![receiver(camera)]));
    let sun = app.world.spawn();
    let mut samples = Vec::new();
    for direction in [Vec3::Y, Vec3::NEG_Y, Vec3::X, Vec3::new(0.6, 0.8, 0.0)] {
        app.world.insert_resource(CloudShadowSun {
            entity: sun,
            direction,
        });
        prepare_frame(&mut app.world).unwrap();
        let before = app
            .world
            .resource::<CloudShadows>()
            .produced_frames
            .load(Ordering::Relaxed);
        let dispatches = app
            .world
            .resource::<CloudShadows>()
            .field_dispatches
            .load(Ordering::Relaxed);
        let mut graph = RenderGraph::frame_scoped(64, 64);
        build_frame(&mut graph, &app.world);
        build_frame(&mut graph, &app.world);
        assert_eq!(
            graph.pass_count(),
            1,
            "one shared producer per admitted frame"
        );
        crate::gpu_tests::execute(&mut app, gpu, &mut graph, &mut TexturePool::new());
        let state = app.world.resource::<CloudShadows>();
        assert_eq!(state.produced_frames.load(Ordering::Relaxed), before + 1);
        assert_eq!(
            state.field_dispatches.load(Ordering::Relaxed),
            dispatches + 1
        );
        assert_eq!(state.encoded.load(Ordering::Acquire), state.generation);
        let volume = state.volume.as_ref().unwrap();
        let metadata = state.fields[0].metadata;
        let bytes =
            crate::gpu_tests::read_texture_bytes(gpu, &volume.texture, 0, volume.texture.size(), 4);
        let values: Vec<f32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|bytes| {
                let depth = f32::from_ne_bytes(*bytes);
                assert!(depth.is_finite() && depth >= 0.0);
                (-depth).exp()
            })
            .collect();
        let side = metadata.tile[3] as usize;
        let minimum = Vec3::from_array(metadata.world_min[..3].try_into().unwrap());
        let scale = Vec3::from_array(metadata.world_scale[..3].try_into().unwrap());
        let mut minimum_transmission = 1.0_f32;
        let mut maximum_transmission = 0.0_f32;
        for y in [0, 1, 15, 31, 32, 48, 62, 63] {
            for x in [0, 17, 63] {
                let z = 31;
                let position = minimum
                    + (Vec3::new(x as f32, y as f32, z as f32) + Vec3::splat(0.5))
                        / (scale * side as f32);
                let expected = reference(position, direction);
                let actual = values[(z * side + y) * side + x];
                assert!(actual.is_finite() && (0.0..=1.0).contains(&actual));
                assert!(
                    (actual - expected).abs() <= 0.0002,
                    "height-resolved transmission at {position:?}/{direction:?}: {actual} vs {expected}"
                );
                minimum_transmission = minimum_transmission.min(actual);
                maximum_transmission = maximum_transmission.max(actual);
            }
        }
        let world_points: Vec<[f32; 4]> = [
            Vec3::new(10.25, 10.25, 22.7),
            Vec3::new(17.2, 31.4, 44.1),
            Vec3::new(33.7, 53.3, 12.6),
        ]
        .map(|cell| {
            (minimum + (cell + Vec3::splat(0.5)) / (scale * side as f32))
                .extend(0.0)
                .to_array()
        })
        .into_iter()
        .collect();
        let filtered = filter::sample(gpu, &volume.view, &metadata, &world_points);
        let direct = quality::direct(gpu, &state.fields[0].field, direction, &world_points);
        assert_eq!(world_points.len(), 3);
        assert_eq!(filtered.len(), 3);
        assert_eq!(direct.len(), 3);
        for ((point, actual), direct) in world_points.iter().zip(filtered).zip(direct) {
            let expected = reference(Vec3::from_array(point[..3].try_into().unwrap()), direction);
            assert!((direct - expected).abs() <= 0.0002);
            assert!(
                (actual[0] - direct).abs() <= 0.025,
                "cache versus canonical direct integral at {point:?}/{direction:?}: {actual:?} vs {direct}"
            );
            assert!(
                (actual[0] - expected).abs() <= 0.025,
                "off-centre cache quality at {point:?}/{direction:?}: {actual:?} vs {expected}"
            );
            assert_eq!(actual[1], 1.0);
        }
        assert!(minimum_transmission < 0.9, "opaque path positive control");
        assert!(maximum_transmission > 0.99, "clear path positive control");
        samples.push(values[(31 * side + 31) * side + 17]);
    }
    assert!(
        (samples[0] - samples[1]).abs() > 0.1,
        "inside-layer upward and downward paths retain their distinct remaining optical depths"
    );
    prepare_view(&mut app.world);
    assert!(app.world.get_resource::<CloudShadowView>().is_some());
    let mut probe_receiver = receiver(camera);
    probe_receiver.capture = true;
    app.world
        .insert_resource(FrameRenderViews(vec![probe_receiver]));
    app.world.resource_mut::<CurrentRenderCamera>().entity = None;
    prepare_view(&mut app.world);
    assert!(
        app.world.get_resource::<CloudShadowView>().is_none(),
        "a probe-only plan cannot fabricate a camera-less fallback receiver"
    );
    app.world.resource_mut::<CurrentRenderCamera>().entity = Some(camera);
    app.world
        .resource_mut::<CurrentRenderCameraOutput>()
        .capture = true;
    prepare_view(&mut app.world);
    assert!(
        app.world.get_resource::<CloudShadowView>().is_some(),
        "the actual retained probe receiver binds its own planned field"
    );
    let target = acacia_render::FrameTargetDescriptor::game_view(1, 1)
        .create(gpu, app.world.resource_mut::<TextureStore>());
    app.world.insert_resource(target.clone());
    app.world
        .resource::<CloudShadows>()
        .encoded
        .store(0, Ordering::Release);
    prepare_view(&mut app.world);
    assert!(app.world.get_resource::<CloudShadowView>().is_none());
    assert!(
        target
            .render_failure()
            .unwrap()
            .contains("did not complete encoding"),
        "an unfinished producer must remain an observable frame failure"
    );
    app.world.remove_resource::<CloudShadowSun>();
    prepare_frame(&mut app.world).unwrap();
    assert!(app.world.resource::<CloudShadows>().fields.is_empty());
    assert!(app.world.get_resource::<CloudShadowView>().is_none());
    let mut graph = RenderGraph::frame_scoped(64, 64);
    build_frame(&mut graph, &app.world);
    assert_eq!(graph.pass_count(), 0);
}

#[test]
fn cache_matches_eight_sample_transport_at_inside_partial_horizontal_and_downward_receivers() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    qualify(&gpu);
}

#[test]
fn portable_cache_matches_eight_sample_transport_at_inside_partial_horizontal_and_downward_receivers(
) {
    let Some(gpu) = crate::gpu_tests::portable_gpu() else {
        return;
    };
    qualify(&gpu);
}

fn qualify_moving(gpu: &GpuDevice) {
    let (mut app, camera, cloud, mut component) = fixture(gpu);
    component.cast_shadows = true;
    component.extinction = 0.001;
    app.world.insert(cloud, component);
    let sun = app.world.spawn();
    app.world.insert_resource(CloudShadowSun {
        entity: sun,
        direction: Vec3::NEG_Y,
    });
    let points = [[0.0, 1500.0, 500.0, 0.0], [0.0, 6500.0, 500.0, 0.0]];
    let mut first_texture = None;
    for shift in [0.0, 5000.0] {
        let mut view = receiver(camera);
        view.inverse_view_projection =
            Mat4::from_translation(Vec3::Y * shift) * view.inverse_view_projection;
        app.world.insert_resource(FrameRenderViews(vec![view]));
        prepare_frame(&mut app.world).unwrap();
        assert_eq!(
            app.world
                .resource::<CloudShadows>()
                .encoded
                .load(Ordering::Acquire),
            0
        );
        let mut graph = RenderGraph::frame_scoped(64, 64);
        build_frame(&mut graph, &app.world);
        crate::gpu_tests::execute(&mut app, gpu, &mut graph, &mut TexturePool::new());
        let state = app.world.resource::<CloudShadows>();
        let volume = state.volume.as_ref().unwrap();
        if let Some(first) = &first_texture {
            assert_eq!(
                &volume.texture, first,
                "movement retains the bounded allocation"
            );
        } else {
            first_texture = Some(volume.texture.clone());
        }
        let values = filter::sample(gpu, &volume.view, &state.fields[0].metadata, &points);
        let active = usize::from(shift > 0.0);
        assert!(values[active][0] < 0.9);
        assert_eq!(
            values[1 - active][0],
            1.0,
            "unsupported old/new receiver is neutral"
        );
        let expected = reference(
            Vec3::from_array(points[active][..3].try_into().unwrap()),
            Vec3::NEG_Y,
        );
        assert!((values[active][0] - expected).abs() <= 0.025);
        assert_eq!(
            state.produced_frames.load(Ordering::Relaxed),
            active as u64 + 1
        );
    }
    app.world
        .get_component_mut::<crate::VolumetricClouds>(cloud)
        .unwrap()
        .cast_shadows = false;
    prepare_frame(&mut app.world).unwrap();
    prepare_view(&mut app.world);
    assert!(app.world.get_resource::<CloudShadowView>().is_none());
    assert!(app.world.resource::<CloudShadows>().fields.is_empty());
    let mut graph = RenderGraph::frame_scoped(64, 64);
    build_frame(&mut graph, &app.world);
    assert_eq!(
        graph.pass_count(),
        0,
        "disabled shadows cannot reuse the previous producer"
    );
}

#[test]
fn moving_receiver_height_reanchors_the_same_volume_and_drops_old_shadow_coverage() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    qualify_moving(&gpu);
}

#[test]
fn portable_moving_receiver_height_reanchors_the_same_volume_and_drops_old_shadow_coverage() {
    let Some(gpu) = crate::gpu_tests::portable_gpu() else {
        return;
    };
    qualify_moving(&gpu);
}

#[path = "filter.rs"]
mod filter;
#[path = "heights.rs"]
mod heights;
#[path = "volume.rs"]
mod volume;

#[path = "quality.rs"]
mod quality;

#[test]
fn procedural_cache_matches_independent_direct_integral_at_representative_fractional_points() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    quality::qualify(&gpu);
}

#[test]
fn portable_procedural_cache_matches_independent_direct_integral_at_representative_fractional_points(
) {
    let Some(gpu) = crate::gpu_tests::portable_gpu() else {
        return;
    };
    quality::qualify(&gpu);
}

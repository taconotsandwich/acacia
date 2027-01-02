//! The same terrain surface and mesh use the canonical forward lighting.
use super::*;
use acacia_core::engine::ToScript;
use acacia_core::{Entity, Vector2, Vector3};
use acacia_light3d::{DiscLight, PointLight3D, RectLight, SpotLight3D};

const LIT_TERRAIN: Extra = Extra {
    registries: TERRAIN_REGISTRIES,
    setup: TERRAIN.setup,
};
const LIT_FLOOR: Extra = Extra {
    registries: GREY_FLOOR.registries,
    setup: GREY_FLOOR.setup,
};

#[derive(Clone, Copy, Debug)]
enum Source {
    Directional,
    Point,
    Spot,
    Rect,
    Disc,
    DiffuseSky,
    SpecularSky,
}

#[derive(Clone, Copy, Debug)]
enum Control {
    Lit,
    Blocked,
    Far,
    Away,
}

fn light(app: &mut App, gpu: &GpuDevice, camera: Entity, source: Source, control: Control) {
    {
        let mut cam = app.world.get_component_mut::<Camera3D>(camera).unwrap();
        let mut exposure = cam.exposure();
        exposure.ev100 = 0.0;
        cam.set_exposure(exposure).unwrap();
    }
    match source {
        Source::DiffuseSky => {
            app.world.insert_resource(crate::uniform_sky::uniform_sky(gpu, 0.8));
        }
        Source::SpecularSky => {
            app.world
                .insert_resource(crate::lighting::reflection_sky(gpu, Vec3::splat(2.0)));
        }
        _ => {
            let entity = app.world.spawn();
            match source {
                Source::Directional => app.world.add_component(
                    entity,
                    DirectionalLight3D::default()
                        .with_intensity(2.0)
                        .unwrap()
                        .with_casts_shadows(true),
                ),
                Source::Point => app.world.add_component(
                    entity,
                    PointLight3D::default()
                        .with_intensity(80000.0)
                        .unwrap()
                        .with_range(100.0)
                        .unwrap()
                        .with_casts_shadows(true),
                ),
                Source::Spot => app.world.add_component(
                    entity,
                    SpotLight3D::default()
                        .with_intensity(80000.0)
                        .unwrap()
                        .with_range(100.0)
                        .unwrap()
                        .with_casts_shadows(true),
                ),
                Source::Rect => app.world.add_component(
                    entity,
                    RectLight::default()
                        .with_intensity(80000.0)
                        .unwrap()
                        .with_size(Vector2::splat(10.0))
                        .unwrap(),
                ),
                Source::Disc => app.world.add_component(
                    entity,
                    DiscLight::default()
                        .with_intensity(80000.0)
                        .unwrap()
                        .with_radius(5.0)
                        .unwrap(),
                ),
                Source::DiffuseSky | Source::SpecularSky => unreachable!(),
            }
            app.world.add_component(
                entity,
                acacia_ecs::Transform3D::identity()
                    .with_local_position(if matches!(control, Control::Far) {
                        Vector3::new(1000.0, -30.0, 0.0)
                    } else {
                        Vector3::new(0.0, -30.0, 0.0)
                    })
                    .with_local_rotation(
                        Quat::from_rotation_x(if matches!(control, Control::Away) {
                            -FRAC_PI_2
                        } else {
                            FRAC_PI_2
                        })
                        .to_script(),
                    )
                    .to_world(),
            );
            if matches!(control, Control::Blocked) {
                super::super::rendering_path::shadow_occluder(app, Vec3::new(0.0, -40.0, 0.0), 8.0);
            }
        }
    }
}

fn parity(gpu: &GpuDevice, path: acacia_render::RenderingPath, source: Source, control: Control) -> [u8; 4] {
    let sample = |extra| {
        lit_below_middle_with(gpu, extra, path, 1, |app, camera| {
            light(app, gpu, camera, source, control);
        })
    };
    let terrain = sample(LIT_TERRAIN);
    let floor = sample(LIT_FLOOR);
    assert_eq!(floor[3], 255, "{source:?}/{control:?}: mesh receiver must draw");
    assert!(
        terrain.iter().zip(floor).all(|(a, b)| a.abs_diff(b) <= 4),
        "path={path:?}, {source:?}/{control:?}: terrain={terrain:?}, mesh={floor:?}"
    );
    floor
}

#[test]
fn forward_terrain_receives_shared_directional_and_local_shadows() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for path in [
        acacia_render::RenderingPath::Forward,
        acacia_render::RenderingPath::ForwardPlus,
    ] {
        for source in [Source::Directional, Source::Point, Source::Spot] {
            let lit = parity(&gpu, path, source, Control::Lit);
            let shadowed = parity(&gpu, path, source, Control::Blocked);
            assert!(
                lit[1] >= 64 && lit[1] >= shadowed[1].saturating_add(64),
                "path={path:?}, {source:?}: positive receiver/shadow required: {lit:?} -> {shadowed:?}"
            );
        }
    }
}

#[test]
fn forward_terrain_receives_shared_diffuse_and_specular_sky() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for path in [
        acacia_render::RenderingPath::Forward,
        acacia_render::RenderingPath::ForwardPlus,
    ] {
        for source in [Source::DiffuseSky, Source::SpecularSky] {
            let lit = parity(&gpu, path, source, Control::Lit);
            assert!(
                lit[1] >= 32,
                "path={path:?}, {source:?}: positive indirect light required: {lit:?}"
            );
        }
    }
}

#[test]
fn forward_terrain_uses_clusters_and_rect_disc_ltc() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let inside = parity(
        &gpu,
        acacia_render::RenderingPath::ForwardPlus,
        Source::Point,
        Control::Lit,
    );
    let outside = parity(
        &gpu,
        acacia_render::RenderingPath::ForwardPlus,
        Source::Point,
        Control::Far,
    );
    assert!(
        inside[1] >= 64 && outside[..3].iter().all(|value| *value <= 3),
        "actual clustered light must reach only its range: {inside:?} -> {outside:?}"
    );
    for path in [
        acacia_render::RenderingPath::Forward,
        acacia_render::RenderingPath::ForwardPlus,
    ] {
        for source in [Source::Rect, Source::Disc] {
            let front = parity(&gpu, path, source, Control::Lit);
            let away = parity(&gpu, path, source, Control::Away);
            assert!(
                front[1] >= 64 && away[..3].iter().all(|value| *value <= 3),
                "path={path:?}, {source:?}: positive LTC/front and dark back required: {front:?} -> {away:?}"
            );
        }
    }
}

fn assert_terrain_layer_filtering(gpu: &GpuDevice, path: acacia_render::RenderingPath, samples: u32) {
    use acacia_app::RenderLayerMask;
    use acacia_ecs::RenderLayers;

    let render_case = |terrain_layers: Option<u32>, light_mask: u32| {
        lit_below_middle_with(gpu, LIT_TERRAIN, path, samples, |app, camera| {
            {
                let mut cam = app.world.get_component_mut::<Camera3D>(camera).unwrap();
                let mut exposure = cam.exposure();
                exposure.ev100 = 0.0;
                cam.set_exposure(exposure).unwrap();
            }
            if let Some(mask) = terrain_layers {
                app.world.register_component::<RenderLayers>("RenderLayers");
                let mut terrain_entity = None;
                app.world
                    .query_each::<(Entity, &Terrain3D), acacia_ecs::Active, ()>(|(entity, _)| {
                        terrain_entity = Some(entity);
                    });
                let terrain_entity = terrain_entity.expect("terrain entity exists");
                app.world.insert(terrain_entity, RenderLayers(mask));
            }
            let sun = app.world.spawn();
            app.world.add_component(
                sun,
                DirectionalLight3D::default()
                    .with_intensity(2.0)
                    .unwrap()
                    .with_casts_shadows(false)
                    .with_layer_mask(RenderLayerMask::new(light_mask)),
            );
            app.world.add_component(
                sun,
                acacia_ecs::Transform3D::identity()
                    .with_local_rotation(Quat::from_rotation_x(FRAC_PI_2).to_script())
                    .to_world(),
            );
        })
    };

    let layer_0 = 1u32 << 0;
    let layer_2 = 1u32 << 2;
    let layer_31 = 1u32 << 31;

    // Terrain on layer 2: layer-0 light misses, layer-2 light hits.
    let miss = render_case(Some(layer_2), layer_0);
    assert!(
        miss[..3].iter().all(|&c| c <= 3),
        "path={path:?} samples={samples}: layer-0 light must miss layer-2 terrain, got {miss:?}"
    );
    let hit = render_case(Some(layer_2), layer_2);
    assert!(
        hit[1] >= 64,
        "path={path:?} samples={samples}: layer-2 light must hit layer-2 terrain, got {hit:?}"
    );

    // Highest bit (layer 31): proves all 32 RenderLayers bits survive deferred packing.
    let miss_high = render_case(Some(layer_31), layer_0);
    assert!(
        miss_high[..3].iter().all(|&c| c <= 3),
        "path={path:?} samples={samples}: layer-0 light must miss layer-31 terrain, got {miss_high:?}"
    );
    let hit_high = render_case(Some(layer_31), layer_31);
    assert!(
        hit_high[1] >= 64,
        "path={path:?} samples={samples}: layer-31 light must hit layer-31 terrain, got {hit_high:?}"
    );

    // Default terrain (no RenderLayers component -> bit 0): layer-2 misses, layer-0 hits.
    let miss_default = render_case(None, layer_2);
    assert!(
        miss_default[..3].iter().all(|&c| c <= 3),
        "path={path:?} samples={samples}: layer-2 light must miss default terrain, got {miss_default:?}"
    );
    let hit_default = render_case(None, layer_0);
    assert!(
        hit_default[1] >= 64,
        "path={path:?} samples={samples}: layer-0 light must hit default terrain, got {hit_default:?}"
    );
}

#[test]
fn forward_terrain_direct_lighting_filters_by_render_layers() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for path in [
        acacia_render::RenderingPath::Forward,
        acacia_render::RenderingPath::ForwardPlus,
    ] {
        assert_terrain_layer_filtering(&gpu, path, 1);
    }
}

#[test]
fn deferred_terrain_direct_lighting_filters_by_render_layers() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for samples in [1, 4] {
        assert_terrain_layer_filtering(&gpu, acacia_render::RenderingPath::Deferred, samples);
    }
}

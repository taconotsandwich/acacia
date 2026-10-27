//! The same terrain surface and mesh use the canonical forward lighting.
use super::*;
use acacia_core::Entity;
use acacia_light3d::{DiscLight, PointLight3D, RectLight, SpotLight3D};
use acacia_shader::ShaderVariantCache;

const LIT_TERRAIN: Extra = Extra {
    registries: &[
        ("acacia-terrain3d", acacia_terrain::TERRAIN_SHADER_VARIANTS),
        (
            "acacia-light3d",
            acacia_light3d::shader_registry::VARIANT_SETS,
        ),
    ],
    setup: TERRAIN.setup,
};
const LIT_FLOOR: Extra = Extra {
    registries: &[(
        "acacia-light3d",
        acacia_light3d::shader_registry::VARIANT_SETS,
    )],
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
    app.world
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .exposure
        .ev100 = 0.0;
    match source {
        Source::DiffuseSky => {
            app.world
                .insert_resource(crate::lighting::uniform_sky(gpu, 0.8));
        }
        Source::SpecularSky => {
            let shaders = app.world.resource::<ShaderVariantCache>().library().clone();
            let brdf = acacia_light3d::IblBrdfLut::new(gpu, &shaders).unwrap();
            app.world.insert_resource(brdf);
            app.world
                .insert_resource(crate::lighting::reflection_sky(gpu, Vec3::splat(2.0)));
        }
        _ => {
            let entity = app.world.spawn();
            match source {
                Source::Directional => app.world.add_component(
                    entity,
                    DirectionalLight3D {
                        intensity: 2.0,
                        casts_shadows: true,
                        ..Default::default()
                    },
                ),
                Source::Point => app.world.add_component(
                    entity,
                    PointLight3D {
                        intensity: 80000.0,
                        range: 100.0,
                        casts_shadows: true,
                        ..Default::default()
                    },
                ),
                Source::Spot => app.world.add_component(
                    entity,
                    SpotLight3D {
                        intensity: 80000.0,
                        range: 100.0,
                        casts_shadows: true,
                        ..Default::default()
                    },
                ),
                Source::Rect => app.world.add_component(
                    entity,
                    RectLight {
                        intensity: 80000.0,
                        size: Vec2::splat(10.0),
                        ..Default::default()
                    },
                ),
                Source::Disc => app.world.add_component(
                    entity,
                    DiscLight {
                        intensity: 80000.0,
                        radius: 5.0,
                        ..Default::default()
                    },
                ),
                Source::DiffuseSky | Source::SpecularSky => unreachable!(),
            }
            app.world.add_component(
                entity,
                GlobalTransform3D {
                    position: if matches!(control, Control::Far) {
                        Vec3::new(1000.0, -30.0, 0.0)
                    } else {
                        Vec3::new(0.0, -30.0, 0.0)
                    },
                    rotation: Quat::from_rotation_x(if matches!(control, Control::Away) {
                        -FRAC_PI_2
                    } else {
                        FRAC_PI_2
                    }),
                    ..Default::default()
                },
            );
            app.world
                .resource_mut::<acacia_light3d::ShadowConfig>()
                .depth_bias = 0.0001;
            if matches!(control, Control::Blocked) {
                super::super::rendering_path::shadow_occluder(app, Vec3::new(0.0, -40.0, 0.0), 8.0);
            }
        }
    }
}

fn parity(gpu: &GpuDevice, path: i64, source: Source, control: Control) -> [u8; 4] {
    let sample = |extra| {
        lit_below_middle_with(gpu, extra, path, 1, |app, camera| {
            light(app, gpu, camera, source, control);
        })
    };
    let terrain = sample(LIT_TERRAIN);
    let floor = sample(LIT_FLOOR);
    assert_eq!(
        floor[3], 255,
        "{source:?}/{control:?}: mesh receiver must draw"
    );
    assert!(
        terrain.iter().zip(floor).all(|(a, b)| a.abs_diff(b) <= 4),
        "path={path}, {source:?}/{control:?}: terrain={terrain:?}, mesh={floor:?}"
    );
    floor
}

#[test]
fn forward_terrain_receives_shared_directional_and_local_shadows() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for path in [0, 1] {
        for source in [Source::Directional, Source::Point, Source::Spot] {
            let lit = parity(&gpu, path, source, Control::Lit);
            let shadowed = parity(&gpu, path, source, Control::Blocked);
            assert!(lit[1] >= 64 && lit[1] >= shadowed[1].saturating_add(64),
                "path={path}, {source:?}: positive receiver/shadow required: {lit:?} -> {shadowed:?}");
        }
    }
}

#[test]
fn forward_terrain_receives_shared_diffuse_and_specular_sky() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for path in [0, 1] {
        for source in [Source::DiffuseSky, Source::SpecularSky] {
            let lit = parity(&gpu, path, source, Control::Lit);
            assert!(
                lit[1] >= 32,
                "path={path}, {source:?}: positive indirect light required: {lit:?}"
            );
        }
    }
}

#[test]
fn forward_terrain_uses_clusters_and_rect_disc_ltc() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let inside = parity(&gpu, 1, Source::Point, Control::Lit);
    let outside = parity(&gpu, 1, Source::Point, Control::Far);
    assert!(
        inside[1] >= 64 && outside[..3].iter().all(|value| *value <= 3),
        "actual clustered light must reach only its range: {inside:?} -> {outside:?}"
    );
    for path in [0, 1] {
        for source in [Source::Rect, Source::Disc] {
            let front = parity(&gpu, path, source, Control::Lit);
            let away = parity(&gpu, path, source, Control::Away);
            assert!(front[1] >= 64 && away[..3].iter().all(|value| *value <= 3),
                "path={path}, {source:?}: positive LTC/front and dark back required: {front:?} -> {away:?}");
        }
    }
}

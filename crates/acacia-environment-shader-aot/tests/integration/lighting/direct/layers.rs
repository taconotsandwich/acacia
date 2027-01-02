//! 3D direct lighting filters receivers by `(light.layer_mask & receiver.RenderLayers) != 0`
//! on both forward and deferred paths, while shadow casters stay unfiltered.

use acacia_core::{Color, Vector2};
use std::f32::consts::PI;

use acacia_app::RenderLayerMask;
use acacia_ecs::RenderLayers;
use acacia_light3d::{DirectionalLight3D, DiscLight, PointLight3D, RectLight, SpotLight3D};
use acacia_material::{LitMaterial, PbrMaterial, StylizedMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::RenderingPath;
use acacia_render3d::{Camera3D, MaterialId, MeshRenderer};
use acacia_shader_test_support::loaded;
use glam::{Quat, Vec3};

use super::lamps::placed;
use super::scene::{Config, LitScene, shader_library};

fn layer_configs() -> [Config; 4] {
    [
        Config {
            path: RenderingPath::Deferred,
            samples: 1,
            scale: 1.0,
            clustered: true,
        },
        Config {
            path: RenderingPath::Deferred,
            samples: 4,
            scale: 1.0,
            clustered: true,
        },
        Config {
            path: RenderingPath::Forward,
            samples: 1,
            scale: 1.0,
            clustered: true,
        },
        Config {
            path: RenderingPath::Forward,
            samples: 4,
            scale: 1.0,
            clustered: true,
        },
    ]
}

fn spawn_kind(scene: &mut LitScene, kind: &str, mask: RenderLayerMask) -> acacia_ecs::Entity {
    let facing_wall = placed(Vec3::new(0.0, 0.0, 1.0), Quat::from_rotation_y(PI));
    match kind {
        "directional" => scene.spawn(
            DirectionalLight3D::default()
                .with_color(Color::WHITE)
                .unwrap()
                .with_intensity(4.0)
                .unwrap()
                .with_casts_shadows(false)
                .with_layer_mask(mask),
            placed(Vec3::ZERO, Quat::from_rotation_y(PI)),
        ),
        "point" => scene.spawn(
            PointLight3D::default()
                .with_color(Color::WHITE)
                .unwrap()
                .with_intensity(40.0)
                .unwrap()
                .with_range(10.0)
                .unwrap()
                .with_casts_shadows(false)
                .with_layer_mask(mask),
            facing_wall,
        ),
        "spot" => scene.spawn(
            SpotLight3D::default()
                .with_color(Color::WHITE)
                .unwrap()
                .with_intensity(40.0)
                .unwrap()
                .with_range(10.0)
                .unwrap()
                .with_outer_angle(0.8)
                .unwrap()
                .with_inner_angle(0.4)
                .unwrap()
                .with_casts_shadows(false)
                .with_layer_mask(mask),
            facing_wall,
        ),
        "rect" => scene.spawn(
            RectLight::default()
                .with_color(Color::WHITE)
                .unwrap()
                .with_intensity(40.0)
                .unwrap()
                .with_size(Vector2::new(1.0, 1.0))
                .unwrap()
                .with_casts_shadows(false)
                .with_layer_mask(mask),
            facing_wall,
        ),
        "disc" => scene.spawn(
            DiscLight::default()
                .with_color(Color::WHITE)
                .unwrap()
                .with_intensity(40.0)
                .unwrap()
                .with_radius(0.5)
                .unwrap()
                .with_casts_shadows(false)
                .with_layer_mask(mask),
            facing_wall,
        ),
        other => panic!("unknown light kind {other}"),
    }
}

fn center_luminance(scene: &mut LitScene) -> f32 {
    let frame = scene.render();
    let pixel = frame.pixel(frame.width / 2, frame.height / 2);
    pixel.max_element() / frame.pre_exposure.max(1e-6)
}

#[test]
fn direct_lighting_filters_by_light_layer_mask_across_paths_and_light_kinds() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let layer_0 = RenderLayerMask::new(0b01);
    let layer_1 = RenderLayerMask::new(0b10);

    for config in layer_configs() {
        let mut scene = LitScene::new(&gpu, &shaders, config);
        scene.without_temporal_accumulation();
        scene.paint(
            PbrMaterial::default()
                .with_base_color(Color::WHITE)
                .with_metallic(0.0)
                .with_roughness(0.8),
        );
        let wall = scene.wall_entity();
        scene.world_mut().register_component::<RenderLayers>("RenderLayers");

        for kind in ["directional", "point", "spot", "rect", "disc"] {
            // Receiver on layer 1: rejected by layer-0 light, lit by layer-1 and ALL.
            scene.world_mut().insert(wall, RenderLayers(layer_1.value()));

            let miss = spawn_kind(&mut scene, kind, layer_0);
            let dark = center_luminance(&mut scene);
            assert!(
                dark < 1e-4,
                "{config} {kind}: layer-0 light must not light a layer-1 receiver, got {dark}"
            );
            scene.despawn(miss);

            let hit = spawn_kind(&mut scene, kind, layer_1);
            let lit = center_luminance(&mut scene);
            assert!(
                lit > 0.05,
                "{config} {kind}: layer-1 light must light a layer-1 receiver, got {lit}"
            );
            scene.despawn(hit);

            let all = spawn_kind(&mut scene, kind, RenderLayerMask::ALL);
            let lit_all = center_luminance(&mut scene);
            assert!(
                (lit_all - lit).abs() < 0.01,
                "{config} {kind}: ALL mask ({lit_all}) should match layer-1 mask ({lit})"
            );
            scene.despawn(all);
        }

        // Default receiver (no RenderLayers component -> RenderLayers::DEFAULT = bit 0).
        scene.world_mut().remove_component::<RenderLayers>(wall);
        let miss_default = spawn_kind(&mut scene, "directional", layer_1);
        let dark_default = center_luminance(&mut scene);
        assert!(
            dark_default < 1e-4,
            "{config}: layer-1 light must not light a default-layer receiver, got {dark_default}"
        );
        scene.despawn(miss_default);

        let hit_default = spawn_kind(&mut scene, "directional", layer_0);
        let lit_default = center_luminance(&mut scene);
        assert!(
            lit_default > 0.05,
            "{config}: layer-0 light must light a default-layer receiver, got {lit_default}"
        );
        scene.despawn(hit_default);
    }
}

#[test]
fn blinn_phong_forward_lit_filters_by_light_layer_mask() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let config = Config {
        path: RenderingPath::Forward,
        samples: 1,
        scale: 1.0,
        clustered: true,
    };
    let mut scene = LitScene::new(&gpu, &shaders, config);
    scene.without_temporal_accumulation();
    let id = MaterialId(acacia_core::AssetId::new());
    scene
        .world_mut()
        .resource_mut::<acacia_material::MaterialStore>()
        .insert(id, LitMaterial::default().with_base_color(Color::WHITE));
    let wall = scene.wall_entity();
    scene
        .world_mut()
        .get_component_mut::<MeshRenderer>(wall)
        .unwrap()
        .set_material(id.into());
    scene.world_mut().register_component::<RenderLayers>("RenderLayers");
    scene.world_mut().insert(wall, RenderLayers(0b10));

    let miss = spawn_kind(&mut scene, "point", RenderLayerMask::new(0b01));
    let dark = center_luminance(&mut scene);
    assert!(
        dark < 1e-4,
        "LitMaterial: layer-0 point light must not light a layer-1 receiver, got {dark}"
    );
    scene.despawn(miss);

    let hit = spawn_kind(&mut scene, "point", RenderLayerMask::new(0b10));
    let lit = center_luminance(&mut scene);
    assert!(
        lit > 0.05,
        "LitMaterial: layer-1 point light must light a layer-1 receiver, got {lit}"
    );
    scene.despawn(hit);
}

#[test]
fn stylized_forward_filters_by_light_layer_mask() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let config = Config {
        path: RenderingPath::Forward,
        samples: 1,
        scale: 1.0,
        clustered: true,
    };
    let mut scene = LitScene::new(&gpu, &shaders, config);
    scene.without_temporal_accumulation();
    let id = MaterialId(acacia_core::AssetId::new());
    scene
        .world_mut()
        .resource_mut::<acacia_material::MaterialStore>()
        .insert(id, StylizedMaterial::default().with_base_color(Color::WHITE));
    let wall = scene.wall_entity();
    scene
        .world_mut()
        .get_component_mut::<MeshRenderer>(wall)
        .unwrap()
        .set_material(id.into());
    scene.world_mut().register_component::<RenderLayers>("RenderLayers");
    scene.world_mut().insert(wall, RenderLayers(0b10));

    let miss = spawn_kind(&mut scene, "directional", RenderLayerMask::new(0b01));
    let dark = center_luminance(&mut scene);
    assert!(
        dark < 1e-4,
        "StylizedMaterial: layer-0 directional light must not light a layer-1 receiver, got {dark}"
    );

    // Adding a layer-1 directional light behind the layer-0 one must select it.
    let hit = spawn_kind(&mut scene, "directional", RenderLayerMask::new(0b10));
    let lit = center_luminance(&mut scene);
    assert!(
        lit > 0.5,
        "StylizedMaterial: layer-1 sun must light a layer-1 receiver with a layer-0 sun present, got {lit}"
    );
    scene.despawn(hit);
    scene.despawn(miss);
}

#[test]
fn shadow_casters_on_other_layers_still_cast_shadows() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = shader_library(&gpu);
    let layer_0 = RenderLayerMask::new(0b01);
    let layer_1 = RenderLayerMask::new(0b10);

    for path in [RenderingPath::Deferred, RenderingPath::Forward] {
        let config = Config {
            path,
            samples: 1,
            scale: 1.0,
            clustered: true,
        };
        let mut scene = LitScene::new(&gpu, &shaders, config);
        scene.without_temporal_accumulation();
        scene.paint(
            PbrMaterial::default()
                .with_base_color(Color::WHITE)
                .with_metallic(0.0)
                .with_roughness(0.8),
        );
        scene.world_mut().register_component::<RenderLayers>("RenderLayers");
        let wall = scene.wall_entity();
        scene.world_mut().insert(wall, RenderLayers(layer_0.value()));

        // Camera sees only layer 0 so the layer-1 occluder stays invisible to the
        // main camera while still casting a shadow onto the layer-0 wall.
        let camera_entity = {
            let mut found = None;
            scene
                .world_mut()
                .query_each::<(acacia_ecs::Entity, &Camera3D), acacia_ecs::Active, ()>(|(e, _)| {
                    found = Some(e);
                });
            found.expect("camera exists")
        };
        scene
            .world_mut()
            .get_component_mut::<Camera3D>(camera_entity)
            .unwrap()
            .set_culling_mask(layer_0);

        let _sun = scene.spawn(
            DirectionalLight3D::default()
                .with_color(Color::WHITE)
                .unwrap()
                .with_intensity(4.0)
                .unwrap()
                .with_casts_shadows(true)
                .with_layer_mask(layer_0),
            placed(Vec3::ZERO, Quat::from_rotation_y(PI)),
        );

        let unoccluded = center_luminance(&mut scene);
        assert!(
            unoccluded > 0.05,
            "{path:?}: baseline layer-0 wall must be lit, got {unoccluded}"
        );

        let wall_material = scene
            .world_mut()
            .get_component::<MeshRenderer>(wall)
            .unwrap()
            .material();
        let caster = scene.world_mut().spawn();
        scene.world_mut().add_component(
            caster,
            acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
        );
        scene.world_mut().add_component(
            caster,
            MeshRenderer::default()
                .with_material(wall_material)
                .with_shadow_casting_mode(acacia_core::ShadowCastingMode::On),
        );
        scene.world_mut().add_component(
            caster,
            acacia_ecs::engine::world_transform_3d(Vec3::new(0.0, 0.0, 1.5), Quat::IDENTITY, Vec3::new(2.0, 2.0, 0.2)),
        );
        scene.world_mut().add_component(caster, RenderLayers(layer_1.value()));

        let occluded = center_luminance(&mut scene);
        assert!(
            occluded < unoccluded * 0.25,
            "{path:?}: layer-1 caster must shadow layer-0 wall (unoccluded={unoccluded}, occluded={occluded})"
        );
    }
}

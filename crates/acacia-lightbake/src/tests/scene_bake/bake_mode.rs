use acacia_core::engine::ToScript;
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI};
use std::path::Path;

use acacia_core::{AssetId, Color, ShadowCastingMode, Vector2, Vector3};
use acacia_ecs::Entity;
use acacia_light3d::{
    DirectionalLight3D, DiscLight, LightBakeMode, LightingBakeProfile, PointLight3D, ProbeVolume, RectLight,
    SpotLight3D,
};
use acacia_loader::Handle;
use acacia_material::{MaterialStore, PbrMaterial};
use acacia_mesh::Mesh;
use acacia_render3d::{GlobalIllumination, MaterialId, MeshRenderer};
use glam::{Quat, Vec3};
use uuid::Uuid;

use super::super::bake_volumes;
use super::super::gather::{VolumeToBake, gather_scene};
use super::super::lightmaps;
use super::super::load::bake_app;
use super::spawn_at;

fn uv1_plane_mesh() -> Mesh {
    let mut mesh = acacia_mesh::plane_mesh();
    *acacia_mesh::engine::positions_mut(&mut mesh) =
        vec![[-0.5, 0.0, -0.5], [-0.5, 0.0, 0.5], [0.5, 0.0, 0.5], [0.5, 0.0, -0.5]];
    *acacia_mesh::engine::normals_mut(&mut mesh) = vec![[0.0, 1.0, 0.0]; 4];
    *acacia_mesh::engine::uv_sets_mut(&mut mesh) = vec![
        vec![[0.0, 0.0]; 4],
        vec![[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]],
    ];
    *acacia_mesh::engine::indices_mut(&mut mesh) = vec![0, 1, 2, 0, 2, 3];
    mesh
}

fn spawn_mesh(
    app: &mut acacia_app::App,
    mesh: Mesh,
    transform: acacia_ecs::Transform3D,
    material: PbrMaterial,
    gi: GlobalIllumination,
    shadow_mode: ShadowCastingMode,
) -> Entity {
    let material_id = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(material_id, material);
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, mesh));
    let entity = app.world.spawn();
    app.world.add_component(entity, transform.to_world());
    app.world
        .add_component(entity, acacia_render3d::engine::mesh_filter_from_handle(handle));
    let mut renderer = MeshRenderer::default()
        .with_material(material_id.into())
        .with_shadow_casting_mode(shadow_mode);
    acacia_render3d::engine::set_mesh_renderer_global_illumination(&mut renderer, gi);
    app.world.add_component(entity, renderer);
    entity
}

fn single_probe_volume(position: Vec3) -> VolumeToBake {
    let mut volume = ProbeVolume::default();
    acacia_light3d::engine::set_probe_volume_size(&mut volume, Vec3::splat(0.5)).unwrap();
    acacia_light3d::engine::set_probe_volume_spacing(&mut volume, 0.5).unwrap();
    VolumeToBake {
        node: Uuid::from_u128(0xAA01),
        volume,
        position,
        rotation: Quat::IDENTITY,
    }
}

fn mean_lightmap_irradiance(data: &acacia_light3d::LightmapData, normal: Vec3) -> Vec3 {
    let [w, h] = data.size();
    let mut sum = Vec3::ZERO;
    let mut count = 0u32;
    for index in 0..(w * h) as usize {
        let sample = acacia_light3d::engine::lightmap_data_sample(data, index).unwrap();
        if sample.validity > 0.0 {
            let value = sample.l0 + sample.l1[0] * normal.x + sample.l1[1] * normal.y + sample.l1[2] * normal.z;
            sum += value.max(Vec3::ZERO);
            count += 1;
        }
    }
    assert!(count > 0, "lightmap must have covered texels");
    sum / count as f32
}

fn mean_probe_irradiance(data: &acacia_light3d::ProbeVolumeData, normal: Vec3) -> (Vec3, Vec3, f32) {
    let count = acacia_light3d::engine::probe_volume_data_probe_count(data);
    let mut l0 = Vec3::ZERO;
    let mut dir = Vec3::ZERO;
    let mut sky = 0.0f32;
    for index in 0..count {
        let sample = acacia_light3d::engine::probe_volume_data_sample(data, index).unwrap();
        l0 += sample.l0;
        dir +=
            (sample.l0 + sample.l1[0] * normal.x + sample.l1[1] * normal.y + sample.l1[2] * normal.z).max(Vec3::ZERO);
        sky += sample.sky_visibility[0];
    }
    (l0 / count as f32, dir / count as f32, sky / count as f32)
}

#[test]
fn realtime_mixed_and_baked_lights_differ_in_probes_and_lightmaps() {
    let down = Quat::from_rotation_x(FRAC_PI_2);
    let run = |mode: LightBakeMode, bounces: u32| {
        let mut app = bake_app();
        let floor = spawn_mesh(
            &mut app,
            uv1_plane_mesh(),
            acacia_ecs::Transform3D::identity().with_local_scale(Vector3::splat(200.0)),
            PbrMaterial::default().with_base_color(Color::WHITE),
            GlobalIllumination::Lightmap,
            ShadowCastingMode::On,
        );
        let sun = spawn_at(&mut app, Vec3::ZERO, down, 1.0);
        app.world.add_component(
            sun,
            DirectionalLight3D::default()
                .with_intensity(1000.0)
                .unwrap()
                .with_angular_diameter(0.0)
                .unwrap()
                .with_bake_mode(mode),
        );
        let names = HashMap::from([(floor, "Floor".to_string())]);
        let nodes = HashMap::from([(floor, Uuid::from_u128(0xBB01))]);
        let scene = gather_scene(&app.world, &names).unwrap();
        let profile = LightingBakeProfile {
            samples: 256,
            bounces,
            seed: 7,
            lightmap_texels_per_unit: 1,
            lightmap_max_size: 4,
            denoise_lightmaps: false,
        };
        let volumes = bake_volumes(
            &scene,
            &[single_probe_volume(Vec3::new(0.0, 1.5, 0.0))],
            &profile,
            &crate::BakeControl::default(),
        )
        .unwrap();
        let maps = lightmaps::bake(
            &app.world,
            &nodes,
            Path::new("room.acacia"),
            &scene,
            &profile,
            &crate::BakeControl::default(),
        )
        .unwrap();
        (volumes[0].1.clone(), maps[0].data.clone())
    };

    // Realtime: ignored completely even with bounces.
    let (rt_probes, rt_map) = run(LightBakeMode::Realtime, 1);
    let (rt_l0, _, _) = mean_probe_irradiance(&rt_probes, Vec3::Y);
    assert_eq!(rt_l0, Vec3::ZERO, "Realtime light must not bake into probes");
    assert_eq!(
        mean_lightmap_irradiance(&rt_map, Vec3::Y),
        Vec3::ZERO,
        "Realtime light must not bake into lightmaps"
    );

    // Mixed: zero direct at bounces=0; bounce-only from the floor at bounces=1.
    let (mixed0_probes, mixed0_map) = run(LightBakeMode::Mixed, 0);
    assert_eq!(
        mean_probe_irradiance(&mixed0_probes, Vec3::Y).0,
        Vec3::ZERO,
        "Mixed light must not bake direct light into probes"
    );
    assert_eq!(
        mean_lightmap_irradiance(&mixed0_map, Vec3::Y),
        Vec3::ZERO,
        "Mixed light must not bake direct light into lightmaps"
    );
    let (mixed1_probes, _) = run(LightBakeMode::Mixed, 1);
    let (_, mixed_up, _) = mean_probe_irradiance(&mixed1_probes, Vec3::Y);
    let (_, mixed_down, _) = mean_probe_irradiance(&mixed1_probes, Vec3::NEG_Y);
    assert!(
        mixed_down.x > 250.0,
        "Mixed light must still bounce off the floor into probes: {mixed_down:?}"
    );
    assert!(
        mixed_up.x < 10.0,
        "Mixed light must not shine directly from above onto probes: {mixed_up:?}"
    );

    // Baked: direct light at bounces=0 into both probes and lightmaps, plus bounce at bounces=1.
    let expected_direct = 0.75 * 1000.0 / PI;
    let (baked0_probes, baked0_map) = run(LightBakeMode::Baked, 0);
    let (baked0_l0, baked0_up, _) = mean_probe_irradiance(&baked0_probes, Vec3::Y);
    assert!(
        (baked0_up.x - expected_direct).abs() < 2.0,
        "Baked sun direct probe irradiance facing +Y: got {}, expected {expected_direct}",
        baked0_up.x
    );
    let baked0_lm = mean_lightmap_irradiance(&baked0_map, Vec3::Y);
    assert!(
        (baked0_lm.x - expected_direct).abs() < 2.0,
        "Baked sun direct lightmap irradiance facing +Y: got {}, expected {expected_direct}",
        baked0_lm.x
    );
    let (baked1_probes, _) = run(LightBakeMode::Baked, 1);
    let (baked1_l0, _, _) = mean_probe_irradiance(&baked1_probes, Vec3::Y);
    assert!(
        baked1_l0.x > baked0_l0.x + 100.0,
        "Baked sun must include floor bounce in addition to direct light: b0={baked0_l0:?}, b1={baked1_l0:?}"
    );
}

#[test]
fn all_five_baked_light_kinds_project_direct_light_into_probes() {
    type LightSpawner = fn(&mut acacia_app::App, LightBakeMode);
    let probe_pos = Vec3::ZERO;
    let expected_direct_up = |mode: LightBakeMode, add: LightSpawner| {
        let mut app = bake_app();
        add(&mut app, mode);
        let scene = gather_scene(&app.world, &HashMap::new()).unwrap();
        let profile = LightingBakeProfile {
            samples: 128,
            bounces: 0,
            seed: 11,
            ..Default::default()
        };
        let volumes = bake_volumes(
            &scene,
            &[single_probe_volume(probe_pos)],
            &profile,
            &crate::BakeControl::default(),
        )
        .unwrap();
        let (_, up, _) = mean_probe_irradiance(&volumes[0].1, Vec3::Y);
        let (_, down_val, _) = mean_probe_irradiance(&volumes[0].1, Vec3::NEG_Y);
        (up.x, down_val.x)
    };

    let kinds: [(&str, LightSpawner); 5] = [
        ("DirectionalLight3D", |app, mode| {
            let e = spawn_at(app, Vec3::ZERO, Quat::from_rotation_x(FRAC_PI_2), 1.0);
            app.world.add_component(
                e,
                DirectionalLight3D::default()
                    .with_intensity(200.0)
                    .unwrap()
                    .with_bake_mode(mode),
            );
        }),
        ("PointLight3D", |app, mode| {
            let e = spawn_at(app, Vec3::new(0.0, 3.0, 0.0), Quat::IDENTITY, 1.0);
            app.world.add_component(
                e,
                PointLight3D::default()
                    .with_intensity(4_000.0)
                    .unwrap()
                    .with_range(20.0)
                    .unwrap()
                    .with_bake_mode(mode),
            );
        }),
        ("SpotLight3D", |app, mode| {
            let e = spawn_at(app, Vec3::new(0.0, 3.0, 0.0), Quat::from_rotation_x(FRAC_PI_2), 1.0);
            app.world.add_component(
                e,
                SpotLight3D::default()
                    .with_intensity(4_000.0)
                    .unwrap()
                    .with_range(20.0)
                    .unwrap()
                    .with_outer_angle(0.8)
                    .unwrap()
                    .with_inner_angle(0.5)
                    .unwrap()
                    .with_bake_mode(mode),
            );
        }),
        ("RectLight", |app, mode| {
            let e = spawn_at(app, Vec3::new(0.0, 3.0, 0.0), Quat::from_rotation_x(FRAC_PI_2), 1.0);
            app.world.add_component(
                e,
                RectLight::default()
                    .with_intensity(4_000.0)
                    .unwrap()
                    .with_size(Vector2::new(1.0, 1.0))
                    .unwrap()
                    .with_bake_mode(mode),
            );
        }),
        ("DiscLight", |app, mode| {
            let e = spawn_at(app, Vec3::new(0.0, 3.0, 0.0), Quat::from_rotation_x(FRAC_PI_2), 1.0);
            app.world.add_component(
                e,
                DiscLight::default()
                    .with_intensity(4_000.0)
                    .unwrap()
                    .with_radius(0.5)
                    .unwrap()
                    .with_bake_mode(mode),
            );
        }),
    ];

    for (name, spawn) in kinds {
        assert_eq!(
            expected_direct_up(LightBakeMode::Realtime, spawn),
            (0.0, 0.0),
            "{name} Realtime must bake nothing"
        );
        assert_eq!(
            expected_direct_up(LightBakeMode::Mixed, spawn),
            (0.0, 0.0),
            "{name} Mixed must not bake direct light at bounces=0"
        );
        let (up, down_val) = expected_direct_up(LightBakeMode::Baked, spawn);
        assert!(
            up > 1.0 && up > down_val,
            "{name} Baked must project direct light from +Y into probes: up={up}, down={down_val}"
        );
    }
}

#[test]
fn shadow_casting_mode_off_on_two_sided_and_shadows_only_in_lightbake() {
    let down = Quat::from_rotation_x(FRAC_PI_2);
    let profile = LightingBakeProfile {
        samples: 64,
        bounces: 1,
        seed: 13,
        lightmap_texels_per_unit: 1,
        lightmap_max_size: 4,
        denoise_lightmaps: false,
    };

    let run_scene = |blocker: Option<(Mesh, Quat, PbrMaterial, ShadowCastingMode, GlobalIllumination)>| {
        let mut app = bake_app();
        let floor = spawn_mesh(
            &mut app,
            uv1_plane_mesh(),
            acacia_ecs::Transform3D::identity().with_local_scale(Vector3::splat(10.0)),
            PbrMaterial::default().with_base_color(Color::WHITE),
            GlobalIllumination::Lightmap,
            ShadowCastingMode::On,
        );
        let floor_node = Uuid::from_u128(0xCC01);
        let blocker_node = Uuid::from_u128(0xCC02);
        let mut names = HashMap::from([(floor, "Floor".to_string())]);
        let mut nodes = HashMap::from([(floor, floor_node)]);
        if let Some((mesh, rotation, material, shadow_mode, blocker_gi)) = blocker {
            let entity = spawn_mesh(
                &mut app,
                mesh,
                acacia_ecs::Transform3D::identity()
                    .with_local_position(Vector3::new(0.0, 3.0, 0.0))
                    .with_local_rotation(rotation.to_script())
                    .with_local_scale(Vector3::new(20.0, 1.0, 20.0)),
                material,
                blocker_gi,
                shadow_mode,
            );
            names.insert(entity, "Blocker".to_string());
            nodes.insert(entity, blocker_node);
        }
        let sun = spawn_at(&mut app, Vec3::ZERO, down, 1.0);
        app.world.add_component(
            sun,
            DirectionalLight3D::default()
                .with_intensity(1000.0)
                .unwrap()
                .with_angular_diameter(0.0)
                .unwrap()
                .with_bake_mode(LightBakeMode::Baked),
        );
        let scene = gather_scene(&app.world, &names).unwrap();
        let volumes = bake_volumes(
            &scene,
            &[single_probe_volume(Vec3::new(0.0, 0.5, 0.0))],
            &profile,
            &crate::BakeControl::default(),
        )
        .unwrap();
        let maps = lightmaps::bake(
            &app.world,
            &nodes,
            Path::new("room.acacia"),
            &scene,
            &profile,
            &crate::BakeControl::default(),
        )
        .unwrap();
        let floor_map = maps
            .iter()
            .find(|m| m.node == floor_node)
            .expect("floor always receives a lightmap");
        let blocker_has_map = maps.iter().any(|m| m.node == blocker_node);
        let floor_irrad = mean_lightmap_irradiance(&floor_map.data, Vec3::Y).x;
        let (_, probe_up, probe_sky) = mean_probe_irradiance(&volumes[0].1, Vec3::Y);
        (floor_irrad, probe_up.x, probe_sky, blocker_has_map)
    };

    let expected_lit = 0.75 * 1000.0 / PI;
    let (unblocked_floor, unblocked_probe, unblocked_sky, _) = run_scene(None);
    assert!(
        (unblocked_floor - expected_lit).abs() < 0.5,
        "unblocked floor direct lightmap irradiance: {unblocked_floor}"
    );
    assert!(
        unblocked_probe > 200.0,
        "unblocked probe must see sun: {unblocked_probe}"
    );
    assert!(
        unblocked_sky > 0.5,
        "unblocked upper hemisphere must see sky above the floor: {unblocked_sky}"
    );

    let plain = PbrMaterial::default().with_base_color(Color::BLACK);
    let double_sided = PbrMaterial::default()
        .with_base_color(Color::BLACK)
        .with_double_sided(true);
    let glowing = PbrMaterial::default()
        .with_base_color(Color::BLACK)
        .with_emissive_color([1.0, 1.0, 1.0])
        .with_emissive_strength(500.0)
        .with_double_sided(true);

    // ShadowCastingMode::Off: must not block baked light or sky visibility, and still receives a lightmap.
    let (off_floor, off_probe, off_sky, off_has_map) = run_scene(Some((
        uv1_plane_mesh(),
        Quat::from_rotation_x(PI),
        plain.clone(),
        ShadowCastingMode::Off,
        GlobalIllumination::Lightmap,
    )));
    assert_eq!(off_floor, unblocked_floor, "Off blocker must not alter floor lightmap");
    assert_eq!(
        off_probe, unblocked_probe,
        "Off blocker must not alter probe irradiance"
    );
    assert_eq!(off_sky, unblocked_sky, "Off blocker must not block sky visibility");
    assert!(
        off_has_map,
        "Off renderer with Lightmap GI must still receive a lightmap"
    );

    // ShadowCastingMode::ShadowsOnly: blocks baked light, does not emit into scene, receives no lightmap.
    let (so_floor, so_probe, _, so_has_map) = run_scene(Some((
        acacia_mesh::cube_mesh(),
        Quat::IDENTITY,
        glowing,
        ShadowCastingMode::ShadowsOnly,
        GlobalIllumination::Lightmap,
    )));
    assert_eq!(
        so_floor, 0.0,
        "ShadowsOnly cube must block baked light and emit nothing"
    );
    assert_eq!(so_probe, 0.0, "ShadowsOnly cube must shadow probes and emit nothing");
    assert!(!so_has_map, "ShadowsOnly renderer must never receive a lightmap");

    // ShadowCastingMode::On: closed cube blocks; front-facing-light single-sided plane does not;
    // back-facing-light plane and double-sided material both block.
    let (on_cube_floor, _, _, _) = run_scene(Some((
        acacia_mesh::cube_mesh(),
        Quat::IDENTITY,
        plain.clone(),
        ShadowCastingMode::On,
        GlobalIllumination::ProbeVolumes,
    )));
    assert_eq!(on_cube_floor, 0.0, "On closed cube must block baked light");

    let (on_front_floor, _, _, _) = run_scene(Some((
        uv1_plane_mesh(),
        Quat::IDENTITY,
        plain.clone(),
        ShadowCastingMode::On,
        GlobalIllumination::ProbeVolumes,
    )));
    assert_eq!(
        on_front_floor, unblocked_floor,
        "On single-sided plane facing the light casts nothing"
    );

    let (on_back_floor, _, _, _) = run_scene(Some((
        uv1_plane_mesh(),
        Quat::from_rotation_x(PI),
        plain.clone(),
        ShadowCastingMode::On,
        GlobalIllumination::ProbeVolumes,
    )));
    assert_eq!(
        on_back_floor, 0.0,
        "On single-sided plane with back facing light must block baked light"
    );

    let (on_ds_floor, _, _, _) = run_scene(Some((
        uv1_plane_mesh(),
        Quat::IDENTITY,
        double_sided,
        ShadowCastingMode::On,
        GlobalIllumination::ProbeVolumes,
    )));
    assert_eq!(
        on_ds_floor, 0.0,
        "On plane with double-sided material must block baked light from both sides"
    );

    // ShadowCastingMode::TwoSided: single-sided plane blocks even when front faces the light.
    let (ts_floor, ts_probe, ts_sky, _) = run_scene(Some((
        uv1_plane_mesh(),
        Quat::IDENTITY,
        plain,
        ShadowCastingMode::TwoSided,
        GlobalIllumination::ProbeVolumes,
    )));
    assert_eq!(ts_floor, 0.0, "TwoSided plane must block baked light on floor lightmap");
    assert_eq!(ts_probe, 0.0, "TwoSided plane must block baked light on probe");
    assert!(
        ts_sky < unblocked_sky - 0.3,
        "TwoSided plane overhead must reduce sky visibility: {ts_sky} vs {unblocked_sky}"
    );
}

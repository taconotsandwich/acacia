use super::*;
use crate::scene_bake::load::bake_app;
use crate::scene_bake::tests::wall;
use acacia_core::AssetId;
use acacia_ecs::WorldTransform3D;
use acacia_loader::Handle;
use acacia_mesh::Mesh;
use glam::{Quat, Vec2};

fn mesh() -> Mesh {
    let mut mesh = acacia_mesh::plane_mesh();
    *acacia_mesh::engine::positions_mut(&mut mesh) =
        vec![[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.5, 0.5, 0.0], [-0.5, 0.5, 0.0]];
    *acacia_mesh::engine::normals_mut(&mut mesh) = vec![[0.0, 0.0, 1.0]; 4];
    *acacia_mesh::engine::uv_sets_mut(&mut mesh) = vec![
        vec![[0.0, 0.0]; 4],
        vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
    ];
    *acacia_mesh::engine::indices_mut(&mut mesh) = vec![0, 1, 2, 0, 2, 3];
    mesh
}

fn target(world: &mut World, mesh: Mesh, scale: f32) -> Entity {
    let entity = world.spawn();
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, mesh));
    world.add_component(entity, acacia_render3d::engine::mesh_filter_from_handle(handle));
    let mut renderer = MeshRenderer::default();
    acacia_render3d::engine::set_mesh_renderer_global_illumination(&mut renderer, GlobalIllumination::Lightmap);
    acacia_render3d::engine::set_mesh_renderer_lightmap_scale(&mut renderer, scale);
    world.add_component(entity, renderer);
    entity
}

#[test]
fn lightmap_raster_uses_uv1_world_transforms_and_density() {
    let mesh = mesh();
    let transform = Affine3A::from_scale_rotation_translation(
        Vec3::new(2.0, 3.0, 1.0),
        Quat::from_rotation_y(0.5),
        Vec3::new(4.0, 2.0, 1.0),
    );
    assert_eq!(lightmap_raster::resolution(&mesh, Affine3A::IDENTITY, 4.0, 64), Ok(4));
    assert_eq!(lightmap_raster::resolution(&mesh, Affine3A::IDENTITY, 8.0, 64), Ok(8));
    assert_eq!(lightmap_raster::resolution(&mesh, transform, 4.0, 8), Ok(8));
    let report = lightmap_raster::lightmap_density(&mesh, transform, 4.0, 8).unwrap();
    assert_eq!(report.resolution, 8);
    assert!(report.capped);
    assert_eq!(report.requested_texels_per_unit, 4.0);
    assert!((report.actual_texels_per_unit - 8.0 / 6.0_f32.sqrt()).abs() < 1e-5);
    assert!(lightmap_raster::lightmap_density(&mesh, transform, f32::NAN, 8).is_err());
    assert!(lightmap_raster::lightmap_density(&mesh, transform, 4.0, 0).is_err());
    let texels = lightmap_raster::rasterize(&mesh, transform, 4).unwrap();
    for y in 0..4 {
        for x in 0..4 {
            let texel = texels[y * 4 + x].unwrap();
            let local = Vec3::new((x as f32 + 0.5) / 4.0 - 0.5, (y as f32 + 0.5) / 4.0 - 0.5, 0.0);
            assert!(texel.position.distance(transform.transform_point3(local)) < 1e-5);
            assert!(texel.normal.distance(Quat::from_rotation_y(0.5) * Vec3::Z) < 1e-5);
        }
    }
}

#[test]
fn directional_lightmaps_preserve_emission_direction_coverage_and_output() {
    let mut app = bake_app();
    let mut mesh = mesh();
    for uv in &mut acacia_mesh::engine::uv_sets_mut(&mut mesh)[1] {
        uv[0] *= 0.5;
    }
    let entity = target(&mut app.world, mesh, 1.0);
    let node = Uuid::from_u128(0x123);
    let nodes = HashMap::from([(entity, node)]);
    let mut scene = BakeScene::new();
    wall(&mut scene, 1.0, 10000.0, 10.0);
    let profile = LightingBakeProfile {
        samples: 2048,
        bounces: 0,
        lightmap_texels_per_unit: 3,
        ..Default::default()
    };
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("room.acacia");
    let maps = bake(
        &app.world,
        &nodes,
        &path,
        &scene,
        &profile,
        &crate::BakeControl::default(),
    )
    .unwrap();
    assert_eq!(maps.len(), 1);
    assert_eq!(maps[0].data.size(), [5, 5]);
    assert_eq!(maps[0].path, LightmapData::baked_path(&path, node));
    let mut covered = 0;
    let mut empty = 0;
    for i in 0..25 {
        let value = acacia_light3d::engine::lightmap_data_sample(&maps[0].data, i).unwrap();
        if value.validity == 0.0 {
            empty += 1;
            assert_eq!(value.l0, Vec3::ZERO);
            assert_eq!(value.l1, [Vec3::ZERO; 3]);
        } else {
            covered += 1;
            let facing = value.l0 + value.l1[2];
            let away = value.l0 - value.l1[2];
            assert!(facing.distance(Vec3::splat(10.0)) < 0.2, "{value:?}");
            assert!(away.length() < 0.2, "{value:?}");
        }
    }
    assert!(covered > 0 && empty > 0);
    let finished = super::super::SceneBake {
        volumes: Vec::new(),
        lightmaps: maps.clone(),
        warnings: Vec::new(),
    };
    finished.write().unwrap();
    assert_eq!(
        LightmapData::from_source(&std::fs::read_to_string(&maps[0].path).unwrap()).unwrap(),
        maps[0].data
    );
    assert_eq!(
        bake(
            &app.world,
            &nodes,
            &path,
            &scene,
            &profile,
            &crate::BakeControl::default()
        )
        .unwrap(),
        maps
    );
}

#[test]
fn analytic_lights_do_not_bake_direct_diffuse_and_disabled_targets_are_skipped() {
    let mut app = bake_app();
    let entity = target(&mut app.world, mesh(), 1.0);
    app.world.add_component(entity, WorldTransform3D::default());
    let nodes = HashMap::from([(entity, Uuid::from_u128(1))]);
    let mut scene = BakeScene::new();
    scene.lights.push(crate::BakeLight::Directional {
        direction: Vec3::NEG_Z,
        color: Vec3::ONE,
        illuminance: 1000.0,
        angular_diameter: 0.0,
    });
    let profile = LightingBakeProfile {
        samples: 64,
        lightmap_texels_per_unit: 2,
        ..Default::default()
    };
    let maps = bake(
        &app.world,
        &nodes,
        Path::new("room.acacia"),
        &scene,
        &profile,
        &crate::BakeControl::default(),
    )
    .unwrap();
    assert!(
        maps[0]
            .data
            .rgba16_float()
            .as_chunks::<4>()
            .0
            .iter()
            .all(|texel| texel[..3] == [0, 0, 0])
    );
    app.world.set_component_enabled::<MeshRenderer>(entity, false);
    assert!(
        bake(
            &app.world,
            &nodes,
            Path::new("room.acacia"),
            &scene,
            &profile,
            &crate::BakeControl::default()
        )
        .unwrap()
        .is_empty()
    );
}

#[test]
fn invalid_uvs_and_overlapping_charts_fail_before_tracing() {
    let mut bad = mesh();
    acacia_mesh::engine::uv_sets_mut(&mut bad).truncate(1);
    assert!(lightmap_raster::resolution(&bad, Affine3A::IDENTITY, 1.0, 16).is_err());
    bad = mesh();
    acacia_mesh::engine::uv_sets_mut(&mut bad)[1][0] = [f32::NAN, 0.0];
    assert!(lightmap_raster::resolution(&bad, Affine3A::IDENTITY, 1.0, 16).is_err());
    bad = mesh();
    acacia_mesh::engine::uv_sets_mut(&mut bad)[1] = vec![Vec2::ZERO.to_array(); 4];
    assert!(lightmap_raster::resolution(&bad, Affine3A::IDENTITY, 1.0, 16).is_err());
    bad = mesh();
    let shifted: Vec<_> = acacia_mesh::engine::positions(&bad)
        .iter()
        .map(|p| [p[0], p[1], 1.0])
        .collect();
    acacia_mesh::engine::positions_mut(&mut bad).extend(shifted);
    acacia_mesh::engine::normals_mut(&mut bad).extend([[0.0, 0.0, 1.0]; 4]);
    for uv in acacia_mesh::engine::uv_sets_mut(&mut bad) {
        uv.extend(uv.clone());
    }
    acacia_mesh::engine::indices_mut(&mut bad).extend([4, 5, 6, 4, 6, 7]);
    assert_eq!(
        lightmap_raster::rasterize(&bad, Affine3A::IDENTITY, 4).unwrap_err(),
        "lightmap UV charts overlap"
    );
}

#[path = "lightmaps_saved.rs"]
mod saved;

#[test]
fn a_low_sample_lightmap_smooths_noise_on_a_flat_surface() {
    let mut app = bake_app();
    let entity = target(&mut app.world, mesh(), 1.0);
    let nodes = HashMap::from([(entity, Uuid::from_u128(3))]);
    let mut scene = BakeScene::new();
    let material = scene
        .add_material(crate::BakeMaterial {
            albedo: Vec3::ZERO,
            emission: Vec3::splat(10.0),
            two_sided: true,
        })
        .unwrap();
    let points = [
        Vec3::new(1.0, -10000.0, -10000.0),
        Vec3::new(1.0, 10000.0, -10000.0),
        Vec3::new(1.0, 10000.0, 10000.0),
        Vec3::new(1.0, -10000.0, 10000.0),
    ];
    scene
        .add_mesh(&points, &[0, 1, 2, 0, 2, 3], Affine3A::IDENTITY, material)
        .unwrap();
    let profile = LightingBakeProfile {
        samples: 8,
        bounces: 0,
        lightmap_texels_per_unit: 12,
        seed: 17,
        ..Default::default()
    };
    let maps = bake(
        &app.world,
        &nodes,
        Path::new("room.acacia"),
        &scene,
        &profile,
        &crate::BakeControl::default(),
    )
    .unwrap();
    let error = |data: &LightmapData| {
        (0..144)
            .map(|index| {
                let sample = acacia_light3d::engine::lightmap_data_sample(data, index).unwrap();
                ((sample.l0 + sample.l1[2]).x - 5.0).powi(2)
            })
            .sum::<f32>()
            / 144.0
    };
    let filtered_error = error(&maps[0].data);
    let raw = bake(
        &app.world,
        &nodes,
        Path::new("room.acacia"),
        &scene,
        &LightingBakeProfile {
            denoise_lightmaps: false,
            ..profile
        },
        &crate::BakeControl::default(),
    )
    .unwrap();
    let raw_error = error(&raw[0].data);
    eprintln!("flat-surface radiance MSE: raw={raw_error}, denoised={filtered_error}");
    assert!(
        filtered_error < 0.5,
        "flat-surface mean squared radiance error: {filtered_error}"
    );
    assert!(filtered_error < raw_error * 0.25);
    assert_eq!(
        maps,
        bake(
            &app.world,
            &nodes,
            Path::new("room.acacia"),
            &scene,
            &profile,
            &crate::BakeControl::default()
        )
        .unwrap()
    );
}

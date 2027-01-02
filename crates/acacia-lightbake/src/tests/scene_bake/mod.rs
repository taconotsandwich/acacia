use acacia_core::engine::{ToGlam, ToScript};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI};

use acacia_core::{AssetId, Color, Vector2, Vector3};
use acacia_ecs::Entity;
use acacia_light3d::{
    DirectionalLight3D, DiscLight, PointLight3D, ProbeVolume, RectLight, SpotLight3D, luminous_intensity,
};
use acacia_loader::Handle;
use acacia_material::{MaterialStore, PbrMaterial};
use acacia_render3d::components::{MaterialId, MeshRenderer};
use glam::{Affine3A, Quat};

use super::gather::{VolumeToBake, gather_lights, gather_scene};
use super::load::bake_app;
use super::*;
use crate::{BakeLight, BakeMaterial, BakeScene};

fn scene_source() -> String {
    format!(
        r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "room"
format_version = {node_format}

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "Probes"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 1.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.ProbeVolume]
mode = "Baked"
size = [2.0, 1.0, 1.0]
spacing = 1.0
blend_distance = 0.5
priority = 2

[[node]]
id = "00000000-0000-0000-0000-000000000011"
name = "Disabled"
order = 1
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.ProbeVolume]
mode = "Baked"
size = [1.0, 1.0, 1.0]
spacing = 1.0
blend_distance = 0.0
priority = 0
__acacia = {{ enabled = false }}

[[node]]
id = "00000000-0000-0000-0000-000000000012"
name = "Sun"
order = 2
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]

[node.components.DirectionalLight3D]
atmosphere_light = "None"
color = [1.0, 1.0, 1.0]
intensity = 1000.0
casts_shadows = true
contact_shadows = false
angular_diameter = 0.00925
shadow_resolution = 1024
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

/// The corners of a cube from -0.5 to 0.5, and its triangles, wound so
/// their front faces look out.
const CUBE_CORNERS: [Vec3; 8] = [
    Vec3::new(-0.5, -0.5, -0.5),
    Vec3::new(0.5, -0.5, -0.5),
    Vec3::new(0.5, 0.5, -0.5),
    Vec3::new(-0.5, 0.5, -0.5),
    Vec3::new(-0.5, -0.5, 0.5),
    Vec3::new(0.5, -0.5, 0.5),
    Vec3::new(0.5, 0.5, 0.5),
    Vec3::new(-0.5, 0.5, 0.5),
];
const CUBE_TRIANGLES: [u32; 36] = [
    0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 3, 7, 6, 3, 6, 2, 0, 4, 7, 0, 7, 3, 1, 2, 6, 1, 6, 5,
];

/// Add a closed box of black walls around `center`, reaching `half` metres
/// out along each axis.
pub(super) fn closed_box(scene: &mut BakeScene, center: Vec3, half: f32, two_sided: bool) {
    let material = scene
        .add_material(BakeMaterial {
            two_sided,
            ..BakeMaterial::diffuse(Vec3::ZERO)
        })
        .unwrap();
    let transform = Affine3A::from_scale_rotation_translation(Vec3::splat(2.0 * half), Quat::IDENTITY, center);
    let added = scene.add_mesh(&CUBE_CORNERS, &CUBE_TRIANGLES, transform, material);
    assert_eq!(added.unwrap(), 12);
}

/// Add a square wall of `half` metres facing +z at height `z`, white and
/// single-sided, or black and emitting `nits` from both faces.
pub(super) fn wall(scene: &mut BakeScene, z: f32, half: f32, nits: f32) {
    let material = if nits > 0.0 {
        BakeMaterial {
            albedo: Vec3::ZERO,
            emission: Vec3::splat(nits),
            two_sided: true,
        }
    } else {
        BakeMaterial::diffuse(Vec3::ONE)
    };
    let material = scene.add_material(material).unwrap();
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| Vec3::new(x * half, y * half, z));
    let added = scene.add_mesh(&corners, &[0, 1, 2, 0, 2, 3], Affine3A::IDENTITY, material);
    assert_eq!(added.unwrap(), 2);
}

fn spawn_at(app: &mut acacia_app::App, position: Vec3, rotation: Quat, scale: f32) -> Entity {
    let entity = app.world.spawn();
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(rotation.to_script())
            .with_local_scale(Vector3::splat(scale))
            .to_world(),
    );
    entity
}

/// A floor of `size` metres whose material emits `nits` from both faces.
fn emissive_floor(app: &mut acacia_app::App, size: f32, nits: f32) -> Entity {
    let material = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        material,
        PbrMaterial::default()
            .with_base_color(acacia_core::Color::BLACK)
            .with_emissive_color([1.0, 1.0, 1.0])
            .with_emissive_strength(nits)
            .with_double_sided(true),
    );
    let mesh = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&mesh);
    acacia_loader::engine::handle_set_loaded(&mesh, acacia_mesh::plane_mesh());
    let floor = spawn_at(app, Vec3::ZERO, Quat::IDENTITY, size);
    app.world
        .add_component(floor, acacia_render3d::engine::mesh_filter_from_handle(mesh));
    app.world
        .add_component(floor, MeshRenderer::default().with_material(material.into()));
    floor
}

#[test]
fn profiles_parse_with_defaults_and_reject_bad_documents() {
    let profile =
        parse_lighting_bake_profile("type = \"acacia.light3d.lightingbakeprofile\"\nsamples = 64\nseed = 9\n").unwrap();
    assert_eq!(
        profile,
        LightingBakeProfile {
            samples: 64,
            bounces: 3,
            seed: 9,
            ..Default::default()
        }
    );
    for invalid in [
        "samples = 64\n",
        "type = \"Graph\"\n",
        "type = \"acacia.light3d.lightingbakeprofile\"\nrays = 4\n",
        "type = \"acacia.light3d.lightingbakeprofile\"\nsamples = 0\n",
        "type = \"acacia.light3d.lightingbakeprofile\"\nsamples = -1\n",
    ] {
        assert!(parse_lighting_bake_profile(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn probe_samples_reflect_the_sh_irradiance_off_a_white_surface() {
    let sh = ShL1 {
        coefficients: [
            Vec3::new(3.0, 2.0, 1.0),
            Vec3::new(-0.5, 0.25, 0.0),
            Vec3::new(0.125, -1.0, 0.5),
            Vec3::new(1.0, 0.0, -0.75),
        ],
    };
    let sample = probe_sample(&sh, 0.5);
    assert_eq!(sample.validity, 0.5);
    for normal in [Vec3::X, Vec3::NEG_Y, Vec3::Z, Vec3::new(1.0, -2.0, 0.5).normalize()] {
        let reflected = sample.l0 + sample.l1[0] * normal.x + sample.l1[1] * normal.y + sample.l1[2] * normal.z;
        let expected = sh.irradiance(normal) / PI;
        assert!((reflected - expected).abs().max_element() < 1e-5, "{normal}");
    }
}

#[test]
fn lights_gather_in_the_renderers_units() {
    let mut app = bake_app();
    let down = Quat::from_rotation_x(FRAC_PI_2);
    let sun = spawn_at(&mut app, Vec3::ZERO, down, 1.0);
    app.world.add_component(
        sun,
        DirectionalLight3D::default()
            .with_color(Color::new(1.0, 0.9, 0.8, 1.0))
            .unwrap()
            .with_intensity(1000.0)
            .unwrap()
            .with_angular_diameter(0.5)
            .unwrap(),
    );
    let lamp = spawn_at(&mut app, Vec3::new(1.0, 2.0, 3.0), Quat::IDENTITY, 2.0);
    app.world.add_component(
        lamp,
        PointLight3D::default()
            .with_intensity(4.0 * PI)
            .unwrap()
            .with_range(10.0)
            .unwrap()
            .with_source_radius(0.1)
            .unwrap(),
    );
    let off = spawn_at(&mut app, Vec3::ZERO, Quat::IDENTITY, 1.0);
    app.world.add_component(off, PointLight3D::default());
    app.world.set_component_enabled::<PointLight3D>(off, false);
    let spot = spawn_at(&mut app, Vec3::Y, down, 1.0);
    app.world.add_component(
        spot,
        SpotLight3D::default()
            .with_intensity(100.0)
            .unwrap()
            .with_range(5.0)
            .unwrap()
            .with_inner_angle(0.25)
            .unwrap()
            .with_outer_angle(0.5)
            .unwrap(),
    );
    let turn = Quat::from_rotation_y(FRAC_PI_2);
    let panel = spawn_at(&mut app, Vec3::new(0.0, 3.0, 0.0), turn, 1.0);
    let rect = RectLight::default()
        .with_intensity(800.0)
        .unwrap()
        .with_size(Vector2::new(2.0, 4.0))
        .unwrap();
    app.world.add_component(panel, rect.clone());
    let round = spawn_at(&mut app, Vec3::NEG_X, turn, 1.0);
    let disc = DiscLight::default()
        .with_intensity(300.0)
        .unwrap()
        .with_radius(0.5)
        .unwrap();
    app.world.add_component(round, disc.clone());

    let spot_light = app.world.get_component::<SpotLight3D>(spot).unwrap().clone();
    assert_eq!(
        gather_lights(&app.world).mixed,
        vec![
            BakeLight::Directional {
                direction: down * Vec3::Z,
                color: Color::new(1.0, 0.9, 0.8, 1.0).to_linear().to_glam().truncate(),
                illuminance: 1000.0,
                angular_diameter: 0.5,
            },
            BakeLight::Point {
                position: Vec3::new(1.0, 2.0, 3.0),
                color: Vec3::ONE,
                intensity: 1.0,
                range: 10.0,
                radius: 0.1,
            },
            BakeLight::Spot {
                position: Vec3::Y,
                direction: down * Vec3::Z,
                color: Vec3::ONE,
                intensity: luminous_intensity(100.0, 0.5_f32.cos()),
                range: 5.0,
                cos_inner: 0.25_f32.cos(),
                cos_outer: 0.5_f32.cos(),
                radius: spot_light.source_radius(),
            },
            BakeLight::Rect {
                center: Vec3::new(0.0, 3.0, 0.0),
                half_u: turn * Vec3::X,
                half_v: turn * Vec3::Y * 2.0,
                color: Vec3::ONE,
                luminance: rect.luminance(),
            },
            BakeLight::Disc {
                center: Vec3::NEG_X,
                normal: turn * Vec3::Z,
                radius: 0.5,
                color: Vec3::ONE,
                luminance: disc.luminance(),
            },
        ]
    );
}

#[test]
fn every_kind_of_light_bakes_the_linear_light_of_its_srgb_color() {
    let mut app = bake_app();
    let color = Color::new(1.0, 0.5, 0.25, 1.0);
    macro_rules! spawn {
        ($($light:ty),*) => {$(
            let entity = spawn_at(&mut app, Vec3::ZERO, Quat::IDENTITY, 1.0);
            app.world
                .add_component(entity, <$light>::default().with_color(color).unwrap());
        )*};
    }
    spawn!(DirectionalLight3D, PointLight3D, SpotLight3D, RectLight, DiscLight);
    let lights = gather_lights(&app.world).mixed;
    assert_eq!(lights.len(), 5);
    for light in lights {
        let (BakeLight::Directional { color, .. }
        | BakeLight::Point { color, .. }
        | BakeLight::Spot { color, .. }
        | BakeLight::Rect { color, .. }
        | BakeLight::Disc { color, .. }) = light;
        // The linear light of sRGB 1, 0.5 and 0.25, as the renderer shades with.
        assert!(
            color.abs_diff_eq(Vec3::new(1.0, 0.214_041_14, 0.050_876_09), 1e-6),
            "{light:?}"
        );
    }
}

#[test]
fn every_kind_of_light_bakes_with_color_temperature_when_enabled() {
    let mut app = bake_app();
    let expected = acacia_light3d::engine::linear_light_color(Color::WHITE, true, 2_000.0);
    macro_rules! spawn {
        ($($light:ty),*) => {$(
            let entity = spawn_at(&mut app, Vec3::ZERO, Quat::IDENTITY, 1.0);
            app.world.add_component(
                entity,
                <$light>::default()
                    .with_use_color_temperature(true)
                    .with_color_temperature(2_000.0)
                    .unwrap(),
            );
        )*};
    }
    spawn!(DirectionalLight3D, PointLight3D, SpotLight3D, RectLight, DiscLight);
    let lights = gather_lights(&app.world).mixed;
    assert_eq!(lights.len(), 5);
    for light in lights {
        let (BakeLight::Directional { color, .. }
        | BakeLight::Point { color, .. }
        | BakeLight::Spot { color, .. }
        | BakeLight::Rect { color, .. }
        | BakeLight::Disc { color, .. }) = light;
        assert!(color.abs_diff_eq(expected, 1e-6), "{light:?}");
    }
}

#[test]
fn probes_above_an_emissive_floor_see_it_below_them() {
    let mut app = bake_app();
    let floor = emissive_floor(&mut app, 200.0, 100.0);
    let names = HashMap::from([(floor, "Floor".to_string())]);
    let scene = gather_scene(&app.world, &names).unwrap();
    assert_eq!(scene.triangle_count(), 2);
    let mut probe_volume = ProbeVolume::default();
    acacia_light3d::engine::set_probe_volume_size(&mut probe_volume, Vec3::ONE).unwrap();
    let volume = VolumeToBake {
        node: Uuid::from_u128(7),
        volume: probe_volume,
        position: Vec3::new(0.0, 1.5, 0.0),
        rotation: Quat::IDENTITY,
    };
    let profile = LightingBakeProfile {
        samples: 1024,
        bounces: 0,
        seed: 3,
        ..Default::default()
    };
    let baked = bake_volumes(
        &scene,
        std::slice::from_ref(&volume),
        &profile,
        &crate::BakeControl::default(),
    )
    .unwrap();
    assert_eq!(baked.len(), 1);
    let (node, data) = &baked[0];
    assert_eq!(*node, Uuid::from_u128(7));
    assert_eq!(data.counts(), [2, 2, 2]);
    // A floor of uniform radiance L fills the lower hemisphere: a white
    // surface facing down reflects L and one facing up reflects nothing,
    // so L1 splits it into l0 = L / 2 and l1.y = -L / 2.
    for index in 0..acacia_light3d::engine::probe_volume_data_probe_count(data) {
        let probe = acacia_light3d::engine::probe_volume_data_sample(data, index).unwrap();
        let tolerance = Vec3::splat(5.0);
        assert!((probe.l0 - Vec3::splat(50.0)).abs().cmplt(tolerance).all(), "{probe:?}");
        assert!(
            (probe.l1[1] + Vec3::splat(50.0)).abs().cmplt(tolerance).all(),
            "{probe:?}"
        );
        for side in [probe.l1[0], probe.l1[2]] {
            assert!(side.abs().cmplt(tolerance).all(), "{probe:?}");
        }
    }
    // The same profile bakes the same probes.
    assert_eq!(
        bake_volumes(&scene, &[volume], &profile, &crate::BakeControl::default()).unwrap(),
        baked
    );
}

#[test]
fn probes_in_walls_move_out_or_take_the_light_around_them() {
    // Probes a metre apart over an emissive floor. A small black box holds
    // one probe near enough its walls to move out; a big one holds another
    // too deep to move, which takes the light of the probes around it.
    let mut scene = BakeScene::new();
    wall(&mut scene, 0.0, 100.0, 100.0);
    closed_box(&mut scene, Vec3::new(-2.0, -0.5, 1.0), 0.2, false);
    closed_box(&mut scene, Vec3::new(1.0, -0.5, 1.0), 0.8, false);
    let mut probe_volume = ProbeVolume::default();
    acacia_light3d::engine::set_probe_volume_size(&mut probe_volume, Vec3::new(4.0, 1.0, 1.0)).unwrap();
    let volume = VolumeToBake {
        node: Uuid::from_u128(8),
        volume: probe_volume,
        position: Vec3::new(0.0, 0.0, 1.5),
        rotation: Quat::IDENTITY,
    };
    let profile = LightingBakeProfile {
        samples: 256,
        bounces: 0,
        seed: 5,
        ..Default::default()
    };
    let (_, data) = &bake_volumes(&scene, &[volume], &profile, &crate::BakeControl::default()).unwrap()[0];
    assert_eq!(data.counts(), [5, 2, 2]);
    let probe = |x: usize, y: usize, z: usize| {
        acacia_light3d::engine::probe_volume_data_sample(data, (z * 2 + y) * 5 + x).unwrap()
    };
    let moved = probe(0, 0, 0);
    assert_eq!(moved.validity, 1.0, "{moved:?}");
    assert!(moved.l0.min_element() > 10.0, "{moved:?}");
    let buried = probe(3, 0, 0);
    assert_eq!(buried.validity, 0.0, "{buried:?}");
    let around: Vec<Vec3> = (0..2)
        .flat_map(|z| (0..2).flat_map(move |y| (2..5).map(move |x| (x, y, z))))
        .filter(|&cell| cell != (3, 0, 0))
        .map(|(x, y, z)| probe(x, y, z).l0)
        .collect();
    let low = around.iter().copied().reduce(Vec3::min).unwrap();
    let high = around.iter().copied().reduce(Vec3::max).unwrap();
    assert!(low.min_element() > 0.0, "{around:?}");
    assert!(
        buried.l0.cmpge(low).all() && buried.l0.cmple(high).all(),
        "{buried:?} is not within {low}..{high}"
    );
}

#[test]
fn a_renderer_whose_mesh_is_not_imported_stops_the_bake() {
    let mut app = bake_app();
    let floor = emissive_floor(&mut app, 1.0, 1.0);
    app.world.add_component(
        floor,
        acacia_render3d::engine::mesh_filter_from_handle(Handle::new(AssetId::new())),
    );
    let names = HashMap::from([(floor, "Floor".to_string())]);
    match gather_scene(&app.world, &names) {
        Err(SceneBakeError::MissingMesh { node }) => assert_eq!(node, "Floor"),
        other => panic!("expected a missing mesh, got {other:?}"),
    }
}

#[test]
fn materials_bake_as_their_base_colour_and_emission() {
    let mut store = MaterialStore::new();
    let metal = MaterialId(AssetId::new());
    store.insert(
        metal,
        PbrMaterial::default()
            .with_base_color(Color::new(1.0, 0.5, 0.25, 1.0))
            .with_metallic(0.75)
            .with_emissive_color([1.0, 0.5, 0.0])
            .with_emissive_strength(4.0),
    );
    let baked = gather::bake_material(Some(&store), metal);
    // A quarter of the linear light of sRGB 1, 0.5 and 0.25.
    assert!(
        baked
            .albedo
            .abs_diff_eq(Vec3::new(0.25, 0.053_510_286, 0.012_719_02), 1e-6),
        "{baked:?}"
    );
    assert_eq!(baked.emission, Vec3::new(4.0, 2.0, 0.0));
    assert!(!baked.two_sided);
    let missing = gather::bake_material(Some(&store), MaterialId(AssetId::new()));
    assert_eq!(missing, BakeMaterial::diffuse(Vec3::ONE));
}

#[test]
fn a_scene_with_nothing_to_bake_says_so() {
    let project = tempfile::tempdir().unwrap();
    let scene = project.path().join("room.acacia");
    let source = scene_source();
    let (probes, _) = source.split_once("[node.components.ProbeVolume]").unwrap();
    std::fs::write(&scene, probes).unwrap();
    let profile = LightingBakeProfile::default();
    let bake = bake_scene_lighting(project.path(), &scene, &profile, &crate::BakeControl::default()).unwrap();
    assert_eq!(bake.paths().count(), 0);
    assert_eq!(
        bake.warnings,
        ["The scene has no enabled probe volumes or lightmap targets; nothing was baked."]
    );
}

#[test]
fn a_saved_scene_bakes_its_enabled_volumes_beside_it() {
    let project = tempfile::tempdir().unwrap();
    let scene = project.path().join("scenes/room.acacia");
    std::fs::create_dir_all(scene.parent().unwrap()).unwrap();
    std::fs::write(&scene, scene_source()).unwrap();
    let profile = LightingBakeProfile {
        samples: 4,
        ..Default::default()
    };
    let bake = bake_scene_lighting(project.path(), &scene, &profile, &crate::BakeControl::default()).unwrap();
    assert_eq!(bake.warnings, Vec::<String>::new());
    assert_eq!(bake.volumes.len(), 1);
    let volume = &bake.volumes[0];
    let node = Uuid::from_u128(0x10);
    assert_eq!(volume.node, node);
    assert_eq!(volume.path, ProbeVolumeData::baked_path(&scene, node));
    assert_eq!(volume.data.counts(), [3, 2, 2]);
    // Nothing in the scene reflects the sun, and the environment is black.
    for index in 0..acacia_light3d::engine::probe_volume_data_probe_count(&volume.data) {
        let probe = acacia_light3d::engine::probe_volume_data_sample(&volume.data, index).unwrap();
        assert_eq!(probe.l0, Vec3::ZERO);
        assert_eq!(probe.l1, [Vec3::ZERO; 3]);
        assert_eq!(probe.validity, 1.0);
    }
    assert!(bake.paths().eq([volume.path.as_path()]));
    bake.write().unwrap();
    let written = std::fs::read(&volume.path).unwrap();
    assert_eq!(
        ProbeVolumeData::from_source(std::str::from_utf8(&written).unwrap()).unwrap(),
        volume.data
    );

    let none = LightingBakeProfile {
        samples: 0,
        ..Default::default()
    };
    assert!(matches!(
        bake_scene_lighting(project.path(), &scene, &none, &crate::BakeControl::default()),
        Err(SceneBakeError::InvalidProfile)
    ));
    let absent = project.path().join("scenes/absent.acacia");
    assert!(matches!(
        bake_scene_lighting(project.path(), &absent, &profile, &crate::BakeControl::default()),
        Err(SceneBakeError::Read { path, .. }) if path == absent
    ));
}

#[test]
fn baked_static_indirect_does_not_freeze_the_sky() {
    let mut scene = BakeScene::new();
    scene.environment = Vec3::splat(10.0);
    let mut probe_volume = ProbeVolume::default();
    acacia_light3d::engine::set_probe_volume_size(&mut probe_volume, Vec3::ONE).unwrap();
    acacia_light3d::engine::set_probe_volume_spacing(&mut probe_volume, 1.0).unwrap();
    let volumes = [VolumeToBake {
        node: Uuid::from_u128(1),
        volume: probe_volume,
        position: Vec3::ZERO,
        rotation: Quat::IDENTITY,
    }];
    let baked = bake_volumes(
        &scene,
        &volumes,
        &LightingBakeProfile::default(),
        &crate::BakeControl::default(),
    )
    .unwrap();
    assert_eq!(
        acacia_light3d::engine::probe_volume_data_sample(&baked[0].1, 0)
            .unwrap()
            .l0,
        Vec3::ZERO
    );
}

#[test]
fn an_authored_lightmap_target_without_a_mesh_stops_the_saved_scene_bake() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("room.acacia");
    let source = scene_source()
        .split("[node.components.ProbeVolume]")
        .next()
        .unwrap()
        .to_owned()
        + r#"[node.components.MeshRenderer]
GlobalIllumination = "Lightmap"
LightmapScale = 1.0
"#;
    std::fs::write(&path, source).unwrap();
    let result = bake_scene_lighting(
        folder.path(),
        &path,
        &LightingBakeProfile {
            samples: 4,
            ..Default::default()
        },
        &crate::BakeControl::default(),
    );
    assert!(
        result.is_err(),
        "a selected lightmap target must produce a lightmap or an actionable error, got {result:?}"
    );
}

mod bake_mode;

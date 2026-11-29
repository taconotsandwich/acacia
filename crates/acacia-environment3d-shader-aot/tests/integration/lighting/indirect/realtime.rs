use super::reflection_assets::{packed_probes, solid};
use super::reflections::center;
use crate::lighting::direct::scene::{Config, LitScene, configs, shader_library};
use crate::lighting::fixture::reflection_sky as sky;
use acacia_core::{AssetId, Entity};
use acacia_ecs::{GlobalTransform3D, RenderLayers};
use acacia_gpu::GpuDevice;
use acacia_light3d::{ReflectionProbe, ReflectionProbeMode, ReflectionProbeUpdate};
use acacia_material::{MaterialStore, PbrMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_render3d::{MaterialId, MeshFilter3D, MeshRenderer3D};
use acacia_shader::ShaderLibrary;
use acacia_shader_test_support::loaded;
use glam::{Mat3, Quat, Vec3};
use std::sync::Arc;

fn check_realtime_capture(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    for config in configs() {
        let mut scene = LitScene::new(gpu, &shaders, config);
        scene.paint(PbrMaterial {
            metallic: 1.0,
            roughness: 0.1,
            ..Default::default()
        });
        scene.world_mut().insert_resource(sky(gpu, Vec3::ZERO));
        let material = MaterialId(AssetId::new());
        scene.world_mut().resource_mut::<MaterialStore>().insert(
            material,
            PbrMaterial {
                base_color: [0.0, 0.0, 0.0, 1.0],
                emissive_color: [0.0, 0.0, 1.0],
                emissive_strength: 64.0,
                ..Default::default()
            },
        );
        let emitter = scene.spawn(
            MeshRenderer3D {
                material,
                ..Default::default()
            },
            GlobalTransform3D {
                // Entirely behind the ordinary camera at z3, facing the probe.
                position: Vec3::Z * 6.0,
                scale: Vec3::new(2.0, 2.0, 0.125),
                ..Default::default()
            },
        );
        scene.world_mut().add_component(
            emitter,
            MeshFilter3D {
                mesh: loaded(cube_mesh()),
                lod_meshes: Vec::new(),
            },
        );
        let baked = packed_probes(&mut scene, vec![solid(Vec3::Z * 16.0)], false);
        let control = center(&mut scene);
        assert!(
            control.z > 2.0,
            "{config}: baked positive control: {control:?}"
        );
        scene.despawn(baked[0].entity);
        assert!(
            center(&mut scene).max_element() < 0.0001,
            "{config}: hidden emission needs a reflection capture"
        );
        let probe = scene.spawn(
            ReflectionProbe {
                mode: ReflectionProbeMode::Realtime,
                time_sliced: false,
                blend_distance: 0.0,
                box_projection: false,
                ..Default::default()
            },
            GlobalTransform3D {
                position: Vec3::Z,
                ..Default::default()
            },
        );
        let got = center(&mut scene);
        assert!(
            got.z > 1.0 && got.x < 0.01 && got.y < 0.01,
            "{config}: realtime probe must reflect hidden blue emission: {got:?}"
        );
        scene.despawn(probe);
        assert!(
            center(&mut scene).max_element() < 0.0001,
            "{config}: removing the realtime probe removes its radiance"
        );
    }
}

#[test]
fn realtime_probe_captures_geometry_outside_the_primary_frustum() {
    for gpu in [
        acacia_gpu_test_support::linked_gpu(),
        acacia_shader_test_support::portable_gpu(),
    ]
    .into_iter()
    .flatten()
    {
        check_realtime_capture(&gpu);
    }
}

fn runtime_scene(gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>, config: Config) -> LitScene {
    let mut scene = LitScene::new(gpu, shaders, config);
    // Publication oracles measure this frame, before temporal reconstruction.
    scene.without_temporal_accumulation();
    scene.paint(PbrMaterial {
        metallic: 1.0,
        roughness: 0.05,
        ..Default::default()
    });
    scene.world_mut().insert_resource(sky(gpu, Vec3::ZERO));
    scene
        .world_mut()
        .register_component::<RenderLayers>("RenderLayers");
    scene.orient_receiver(Quat::IDENTITY, 1);
    scene
}

fn emitter(
    scene: &mut LitScene,
    position: Vec3,
    rotation: Quat,
    scale: Vec3,
    color: Vec3,
) -> MaterialId {
    let material = MaterialId(AssetId::new());
    repaint(scene, material, color);
    let entity = scene.spawn(
        MeshRenderer3D {
            material,
            ..Default::default()
        },
        GlobalTransform3D {
            position,
            rotation,
            scale,
        },
    );
    scene.world_mut().add_component(
        entity,
        MeshFilter3D {
            mesh: loaded(cube_mesh()),
            lod_meshes: Vec::new(),
        },
    );
    scene.world_mut().add_component(entity, RenderLayers(2));
    material
}

fn repaint(scene: &mut LitScene, material: MaterialId, color: Vec3) {
    scene.world_mut().resource_mut::<MaterialStore>().insert(
        material,
        PbrMaterial {
            base_color: [0.0, 0.0, 0.0, 1.0],
            emissive_color: color.to_array(),
            emissive_strength: 64.0,
            ..Default::default()
        },
    );
}

fn probe(scene: &mut LitScene, update: ReflectionProbeUpdate, sliced: bool) -> Entity {
    scene.spawn(
        ReflectionProbe {
            mode: ReflectionProbeMode::Realtime,
            update,
            time_sliced: sliced,
            culling_mask: 2,
            blend_distance: 0.0,
            box_projection: false,
            ..Default::default()
        },
        GlobalTransform3D::default(),
    )
}

fn unchanged(got: Vec3, expected: Vec3, message: &str) {
    assert!(
        (got - expected).abs().max_element() < 0.03,
        "{message}: got{got:?} expected{expected:?}"
    );
}

fn check_policies(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    for config in configs() {
        let mut scene = runtime_scene(gpu, &shaders, config);
        let card = emitter(
            &mut scene,
            Vec3::Z * 6.0,
            Quat::IDENTITY,
            Vec3::new(4.0, 4.0, 0.1),
            Vec3::Z,
        );
        assert!(
            center(&mut scene).max_element() < 0.0001,
            "{config}: ordinary layer excludes emitter"
        );
        let entity = probe(&mut scene, ReflectionProbeUpdate::OnLoad, false);
        let blue = center(&mut scene);
        assert!(
            blue.z > 1.0 && blue.x < 0.01 && blue.y < 0.01,
            "{config}: initial OnLoad{blue:?}"
        );
        assert!(
            scene
                .world_mut()
                .get_component::<acacia_render3d::Camera3D>(entity)
                .is_none()
        );
        assert_eq!(
            scene
                .world_mut()
                .get_component::<GlobalTransform3D>(entity)
                .unwrap()
                .position,
            Vec3::ZERO
        );
        repaint(&mut scene, card, Vec3::Y);
        unchanged(center(&mut scene), blue, "OnLoad keeps its complete image");
        assert!(ReflectionProbe::request_capture(scene.world_mut(), entity));
        let green = center(&mut scene);
        assert!(
            green.y > 1.0 && green.z < 0.01,
            "{config}: explicit refresh{green:?}"
        );
        scene
            .world_mut()
            .get_component_mut::<ReflectionProbe>(entity)
            .unwrap()
            .update = ReflectionProbeUpdate::EveryFrame;
        repaint(&mut scene, card, Vec3::X);
        let red = center(&mut scene);
        assert!(
            red.x > 1.0 && red.y < 0.01,
            "{config}: EveryFrame refresh{red:?}"
        );
        scene
            .world_mut()
            .get_component_mut::<ReflectionProbe>(entity)
            .unwrap()
            .update = ReflectionProbeUpdate::OnDemand;
        repaint(&mut scene, card, Vec3::Z);
        unchanged(center(&mut scene), red, "OnDemand waits for request");
        assert!(ReflectionProbe::request_capture(scene.world_mut(), entity));
        let blue = center(&mut scene);
        assert!(
            blue.z > 1.0 && blue.x < 0.01,
            "{config}: requested blue{blue:?}"
        );
        scene
            .world_mut()
            .get_component_mut::<ReflectionProbe>(entity)
            .unwrap()
            .time_sliced = true;
        let second_camera = scene.duplicate_camera();
        repaint(&mut scene, card, Vec3::Y);
        assert!(ReflectionProbe::request_capture(scene.world_mut(), entity));
        for face in 1..6 {
            unchanged(
                center(&mut scene),
                blue,
                &format!("{config}: two outputs, incomplete face{face}"),
            );
        }
        let green = center(&mut scene);
        assert!(
            green.y > 1.0 && green.z < 0.01,
            "{config}: sixth face publishes{green:?}"
        );
        scene.despawn(second_camera);
        scene.set_exposure(3.0);
        unchanged(
            center(&mut scene),
            green,
            "capture radiance is independent of ordinary exposure",
        );
        scene
            .world_mut()
            .get_component_mut::<ReflectionProbe>(entity)
            .unwrap()
            .time_sliced = false;
        repaint(&mut scene, card, Vec3::Z);
        assert!(ReflectionProbe::request_capture(scene.world_mut(), entity));
        unchanged(
            center(&mut scene),
            blue,
            "fresh blue capture at EV3 matches scene radiance captured at EV0",
        );
        repaint(&mut scene, card, Vec3::Y);
        assert!(ReflectionProbe::request_capture(scene.world_mut(), entity));
        unchanged(
            center(&mut scene),
            green,
            "fresh green capture at EV3 matches scene radiance captured at EV0",
        );
        scene
            .world_mut()
            .get_component_mut::<ReflectionProbe>(entity)
            .unwrap()
            .time_sliced = true;
        scene.set_exposure(0.0);
        repaint(&mut scene, card, Vec3::X);
        assert!(ReflectionProbe::request_capture(scene.world_mut(), entity));
        unchanged(
            center(&mut scene),
            green,
            "old image while requested cycle begins",
        );
        unchanged(
            center(&mut scene),
            green,
            "old image while second face completes",
        );
        scene
            .world_mut()
            .get_component_mut::<ReflectionProbe>(entity)
            .unwrap()
            .culling_mask = 0;
        for face in 1..6 {
            unchanged(
                center(&mut scene),
                green,
                &format!("mask invalidates pending face{face}"),
            );
        }
        assert!(
            center(&mut scene).max_element() < 0.0001,
            "{config}: mask0 complete image is black"
        );
        scene
            .world_mut()
            .get_component_mut::<ReflectionProbe>(entity)
            .unwrap()
            .culling_mask = 2;
        assert!(ReflectionProbe::request_capture(scene.world_mut(), entity));
        for _ in 1..6 {
            assert!(center(&mut scene).max_element() < 0.0001);
        }
        let red = center(&mut scene);
        assert!(
            red.x > 1.0 && red.y < 0.01,
            "{config}: restored capture mask{red:?}"
        );
        scene
            .world_mut()
            .set_component_enabled::<ReflectionProbe>(entity, false);
        assert!(center(&mut scene).max_element() < 0.0001);
        {
            let p = scene
                .world_mut()
                .get_component_mut::<ReflectionProbe>(entity)
                .unwrap();
            p.update = ReflectionProbeUpdate::OnLoad;
            p.time_sliced = true;
        }
        scene
            .world_mut()
            .set_component_enabled::<ReflectionProbe>(entity, true);
        for _ in 1..6 {
            assert!(
                center(&mut scene).max_element() < 0.0001,
                "fresh sliced probe is unpublished"
            );
        }
        assert!(center(&mut scene).x > 1.0);
        scene
            .world_mut()
            .get_component_mut::<ReflectionProbe>(entity)
            .unwrap()
            .mode = ReflectionProbeMode::Baked;
        assert!(
            center(&mut scene).max_element() < 0.0001,
            "identity-free Baked cannot reuse a runtime image"
        );
        {
            let p = scene
                .world_mut()
                .get_component_mut::<ReflectionProbe>(entity)
                .unwrap();
            p.mode = ReflectionProbeMode::Realtime;
            p.time_sliced = false;
        }
        assert!(center(&mut scene).x > 1.0);
        scene.despawn(entity);
        assert!(center(&mut scene).max_element() < 0.0001);
    }
}

fn check_orientations(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    let axes = [
        (Vec3::X, Vec3::Y, Vec3::X),
        (Vec3::NEG_X, Vec3::Y, Vec3::Y),
        (Vec3::Y, Vec3::NEG_Z, Vec3::new(1.0, 0.0, 1.0)),
        (Vec3::NEG_Y, Vec3::Z, Vec3::new(1.0, 1.0, 0.0)),
        (Vec3::Z, Vec3::Y, Vec3::Z),
        (Vec3::NEG_Z, Vec3::Y, Vec3::new(0.0, 1.0, 1.0)),
    ];
    for config in configs() {
        let mut scene = runtime_scene(gpu, &shaders, config);
        for (direction, up, color) in axes {
            let rotation = Quat::from_mat3(&Mat3::from_cols(up.cross(direction), up, direction));
            emitter(
                &mut scene,
                direction * 6.0,
                rotation,
                Vec3::new(4.0, 4.0, 0.1),
                color,
            );
        }
        assert!(center(&mut scene).max_element() < 0.0001);
        let entity = probe(&mut scene, ReflectionProbeUpdate::OnLoad, false);
        for (direction, up, color) in axes {
            let rotation = Quat::from_mat3(&Mat3::from_cols(up.cross(direction), up, direction));
            scene.orient_receiver(rotation, 1);
            let got = center(&mut scene);
            assert!(
                got.max_element() > 1.0 && got.is_finite(),
                "{config}: face{direction:?} must be lit{got:?}"
            );
            assert!(
                (got / got.max_element() - color).abs().max_element() < 0.06,
                "{config}: face{direction:?} got{got:?} expected{color:?}"
            );
        }
        scene.orient_receiver(Quat::IDENTITY, 1);
        emitter(
            &mut scene,
            Vec3::new(2.0, 0.0, 5.8),
            Quat::IDENTITY,
            Vec3::new(2.0, 4.0, 0.1),
            Vec3::X,
        );
        assert!(ReflectionProbe::request_capture(scene.world_mut(), entity));
        let frame = scene.render();
        let left = frame.pixel(frame.width / 4, frame.height / 2);
        let right = frame.pixel(frame.width * 3 / 4, frame.height / 2);
        assert!(
            right.x > 1.0 && left.z > 1.0 && right.x > left.x + 1.0 && left.z > right.z + 1.0,
            "{config}: asymmetric +Z patch must preserve handedness: left{left:?} right{right:?}"
        );
        scene
            .world_mut()
            .get_component_mut::<ReflectionProbe>(entity)
            .unwrap()
            .culling_mask = 0;
        assert!(ReflectionProbe::request_capture(scene.world_mut(), entity));
        assert!(
            center(&mut scene).max_element() < 0.0001,
            "{config}: no captured geometry after mask0"
        );
    }
}

#[test]
fn realtime_probe_policies_six_frame_publication_and_lifecycle_use_one_frame_owner() {
    for gpu in [
        acacia_gpu_test_support::linked_gpu(),
        acacia_shader_test_support::portable_gpu(),
    ]
    .into_iter()
    .flatten()
    {
        check_policies(&gpu);
    }
}

#[test]
fn realtime_probe_six_faces_and_asymmetric_patch_keep_cube_orientation_and_capture_mask() {
    for gpu in [
        acacia_gpu_test_support::linked_gpu(),
        acacia_shader_test_support::portable_gpu(),
    ]
    .into_iter()
    .flatten()
    {
        check_orientations(&gpu);
    }
}

mod controls;
mod geometry;

mod bake;
mod cloud_shadows;

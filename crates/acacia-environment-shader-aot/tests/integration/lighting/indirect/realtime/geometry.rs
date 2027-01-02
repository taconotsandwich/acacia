use super::*;
use acacia_core::engine::EntityBits;
use acacia_core::engine::ToScript;
use acacia_core::{Aabb3D, Matrix4x4};
use acacia_ecs::Active;
use acacia_render::FrameTarget;
use acacia_render3d::{
    InstanceData, InstanceRange, SkinnedMeshGpuStore, SkinnedMeshRenderer, StaticInstanceBatch, StaticInstanceBatches,
    StaticInstanceOwner,
};
use bytemuck::Zeroable;
use glam::Mat4;

fn measured(scene: &mut LitScene) -> Vec3 {
    let value = center(scene);
    scene.world_mut().resource::<FrameTarget>().render_result().unwrap();
    value
}

fn emitter_entity(scene: &mut LitScene, material: MaterialId) -> Entity {
    let mut entities = Vec::new();
    scene
        .world_mut()
        .query_each::<(Entity, &MeshRenderer), Active, ()>(|(entity, renderer)| {
            if renderer.material() == material {
                entities.push(entity);
            }
        });
    assert_eq!(entities.len(), 1);
    scene
        .world_mut()
        .get_component_mut::<MeshRenderer>(entities[0])
        .unwrap()
        .set_shadow_casting_mode(acacia_core::ShadowCastingMode::Off);
    entities[0]
}

fn static_pose(scene: &mut LitScene, entity: Entity, material: MaterialId, position: Vec3) {
    let scale = Vec3::new(4.0, 4.0, 0.1);
    let instances = [Vec3::splat(1000.0), position].map(|position| {
        let model = Mat4::from_scale_rotation_translation(scale, Quat::IDENTITY, position).to_cols_array_2d();
        InstanceData {
            model_matrix: model,
            previous_model_matrix: model,
            entity_index: entity.index(),
            ..InstanceData::zeroed()
        }
    });
    scene.world_mut().resource_mut::<StaticInstanceBatches>().insert(
        StaticInstanceOwner { entity, key: 0 },
        instances.to_vec(),
        vec![StaticInstanceBatch {
            mesh: loaded(cube_mesh()),
            runtime_mesh: None,
            material,
            range: InstanceRange { first: 1, count: 1 },
            bounds: Aabb3D::new(
                (position - scale * 0.5).to_script(),
                (position + scale * 0.5).to_script(),
            ),
            shadow_casting_mode: acacia_core::ShadowCastingMode::Off,
            sort_layer: Default::default(),
            sort_order: Default::default(),
            moving: false,
        }],
    );
}

fn check_current_geometry(gpu: &GpuDevice, skinned: bool) {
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
        let entity = emitter_entity(&mut scene, card);
        if skinned {
            let count = acacia_render3d::engine::mesh_filter_handle(
                &scene.world_mut().get_component::<MeshFilter>(entity).unwrap(),
            )
            .get()
            .unwrap()
            .vertex_count();
            let mut skin = SkinnedMeshRenderer::default();
            skin.set_skinning(
                vec![Matrix4x4::IDENTITY],
                acacia_core::SkinInfluences::new(
                    vec![1; count],
                    vec![acacia_core::SkinInfluence { joint: 0, weight: 1.0 }; count],
                )
                .unwrap(),
            );
            scene.world_mut().add_component(entity, skin);
        } else {
            scene.world_mut().remove_component::<MeshRenderer>(entity);
            assert!(scene.world_mut().get_component::<MeshRenderer>(entity).is_none());
            static_pose(&mut scene, entity, card, Vec3::Z * 6.0);
        }
        assert!(measured(&mut scene).max_element() < 0.0001);
        let reflection = probe(&mut scene, ReflectionProbeUpdate::OnDemand, false);
        assert!(acacia_light3d::engine::request_reflection_probe_capture(
            scene.world_mut(),
            reflection
        ));
        let blue = measured(&mut scene);
        assert!(
            blue.z > 1.0 && blue.x < 0.01 && blue.y < 0.01,
            "{config} skinned={skinned}: hidden geometry capture: {blue:?}"
        );
        if skinned {
            assert!(
                scene
                    .world_mut()
                    .resource::<SkinnedMeshGpuStore>()
                    .get(entity)
                    .is_some()
            );
            scene
                .world_mut()
                .get_component_mut::<SkinnedMeshRenderer>(entity)
                .unwrap()
                .set_skin_matrices(vec![Mat4::from_translation(Vec3::Y * 8.0).to_script()]);
        } else {
            static_pose(&mut scene, entity, card, Vec3::Z * 6.0 + Vec3::Y * 32.0);
        }
        assert!(acacia_light3d::engine::request_reflection_probe_capture(
            scene.world_mut(),
            reflection
        ));
        let moved = measured(&mut scene);
        assert!(
            moved.max_element() < 0.01,
            "{config} skinned={skinned}: current geometry moved off reflection ray: {moved:?}"
        );
        if skinned {
            scene
                .world_mut()
                .get_component_mut::<SkinnedMeshRenderer>(entity)
                .unwrap()
                .set_skin_matrices(vec![Matrix4x4::IDENTITY]);
        } else {
            static_pose(&mut scene, entity, card, Vec3::Z * 6.0);
        }
        repaint(&mut scene, card, Vec3::X);
        assert!(acacia_light3d::engine::request_reflection_probe_capture(
            scene.world_mut(),
            reflection
        ));
        let returned = measured(&mut scene);
        assert!(
            returned.x > 1.0 && returned.y < 0.01 && returned.z < 0.01,
            "{config} skinned={skinned}: restored current pose and material: {returned:?}"
        );
        unchanged(
            returned,
            Vec3::X * blue.z,
            "same current geometry restores the measured radiance",
        );
        scene.despawn(reflection);
        assert!(measured(&mut scene).max_element() < 0.0001);
        eprintln!("{config} skinned={skinned}: blue/moved/red/removal witnesses completed");
    }
}

#[test]
fn realtime_capture_uses_static_batch_ranges_and_current_replacements() {
    for gpu in [
        acacia_gpu_test_support::linked_gpu(),
        acacia_shader_test_support::portable_gpu(),
    ]
    .into_iter()
    .flatten()
    {
        check_current_geometry(&gpu, false);
    }
}

#[test]
fn realtime_capture_uses_current_skinned_deformation() {
    for gpu in [
        acacia_gpu_test_support::linked_gpu(),
        acacia_shader_test_support::portable_gpu(),
    ]
    .into_iter()
    .flatten()
    {
        check_current_geometry(&gpu, true);
    }
}

fn broad_influence(scene: &mut LitScene, entity: Entity) {
    let mut probe = scene.world_mut().get_component_mut::<ReflectionProbe>(entity).unwrap();
    probe.set_size(Vector3::splat(40.0)).unwrap();
    probe.set_blend_distance(0.0).unwrap();
    probe.set_box_projection(false);
    probe.set_importance(0);
}

fn check_shared_atlas(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    for config in configs() {
        let mut scene = runtime_scene(gpu, &shaders, config);
        let mut front = None;
        for sign in [1.0, -1.0] {
            let card = emitter(
                &mut scene,
                Vec3::Z * (6.0 * sign),
                Quat::IDENTITY,
                Vec3::new(4.0, 4.0, 0.1),
                Vec3::X,
            );
            emitter_entity(&mut scene, card);
            if sign > 0.0 {
                front = Some(card);
            }
        }
        let baked = packed_probes(&mut scene, vec![solid(Vec3::Z * 16.0)], false);
        let baked_entity = baked[0].entity;
        broad_influence(&mut scene, baked_entity);
        let blue = measured(&mut scene);
        assert!(blue.z > 2.0 && blue.x < 0.01 && blue.y < 0.01);
        assert!(
            scene
                .world_mut()
                .set_component_enabled::<ReflectionProbe>(baked_entity, false)
        );
        assert!(measured(&mut scene).max_element() < 0.0001);
        let runtime = probe(&mut scene, ReflectionProbeUpdate::OnDemand, false);
        broad_influence(&mut scene, runtime);
        assert!(acacia_light3d::engine::request_reflection_probe_capture(
            scene.world_mut(),
            runtime
        ));
        let red = measured(&mut scene);
        assert!(red.x > 1.0 && red.y < 0.01 && red.z < 0.01);
        scene.orient_receiver(Quat::from_rotation_y(std::f32::consts::PI), 1);
        let opposite = measured(&mut scene);
        assert!(
            opposite.x > 1.0 && opposite.y < 0.01 && opposite.z < 0.01,
            "{config}: previous opposite face must contain radiance before exclusion control: {opposite:?}"
        );
        scene.orient_receiver(Quat::IDENTITY, 1);
        assert!(
            scene
                .world_mut()
                .set_component_enabled::<ReflectionProbe>(baked_entity, true)
        );
        unchanged(
            measured(&mut scene),
            (blue + red) * 0.5,
            "baked and realtime probes share equal-importance atlas blending",
        );
        repaint(&mut scene, front.unwrap(), Vec3::Y);
        assert!(acacia_light3d::engine::request_reflection_probe_capture(
            scene.world_mut(),
            runtime
        ));
        let expected_green = Vec3::Y * red.x;
        unchanged(
            measured(&mut scene),
            (blue + expected_green) * 0.5,
            "complete runtime replacement preserves the baked atlas layer",
        );
        assert!(
            scene
                .world_mut()
                .set_component_enabled::<ReflectionProbe>(baked_entity, false)
        );
        let green = measured(&mut scene);
        assert!(
            green.y > 1.0 && green.x < 0.01 && green.z < 0.01,
            "{config}: capture excludes prior realtime red and baked blue at the emitter: {green:?}"
        );
        unchanged(
            green,
            expected_green,
            "fresh runtime image contains scene radiance only",
        );
        scene.despawn(runtime);
        assert!(measured(&mut scene).max_element() < 0.0001);
        assert!(
            scene
                .world_mut()
                .set_component_enabled::<ReflectionProbe>(baked_entity, true)
        );
        unchanged(measured(&mut scene), blue, "baked source survives runtime retirement");
        eprintln!("{config}: baked/runtime/opposite-face/exclusion/retirement witnesses completed");
    }
}

#[test]
fn baked_and_realtime_probes_share_atlas_without_capture_feedback() {
    for gpu in [
        acacia_gpu_test_support::linked_gpu(),
        acacia_shader_test_support::portable_gpu(),
    ]
    .into_iter()
    .flatten()
    {
        check_shared_atlas(&gpu);
    }
}

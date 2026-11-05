use super::*;
use crate::lighting::direct::probe::{InstanceProbe, InstanceProbeFeature};
use acacia_material::gpu_driven_unlit::UnlitGpuDrivenState;
use acacia_material::{DrawLists, GpuDrivenUnlitConfig, UnlitMaterial};
use acacia_render3d::InstanceData;
use glam::Mat4;

fn routed_default(scene: &mut LitScene, entity: Entity) -> bool {
    let world = scene.world_mut();
    world.get_resource::<UnlitGpuDrivenState>().is_some()
        && world
            .resource::<DrawLists>()
            .unlit
            .iter()
            .all(|draw| draw.entity_index != entity.index())
}

fn foreground_color(scene: &mut LitScene, material: MaterialId, color: Vec3) {
    scene.world_mut().resource_mut::<MaterialStore>().insert(
        material,
        UnlitMaterial {
            base_color: color.extend(1.0).to_array(),
            ..Default::default()
        },
    );
}

fn generic_color(scene: &mut LitScene, material: MaterialId, color: Vec3) {
    scene.world_mut().resource_mut::<MaterialStore>().insert(
        material,
        PbrMaterial {
            base_color: [0.0, 0.0, 0.0, 1.0],
            metallic: 1.0,
            emissive_color: color.to_array(),
            emissive_strength: 4.0,
            ..Default::default()
        },
    );
}

fn default_samples(
    scene: &mut LitScene,
    gpu: &GpuDevice,
    instances: &InstanceProbe,
) -> (Vec3, Vec3, Vec<InstanceData>) {
    let frame = scene.render();
    (
        frame.pixel(frame.width / 4, frame.height / 2) / frame.pre_exposure,
        frame.pixel(frame.width * 3 / 4, frame.height / 2) / frame.pre_exposure,
        instances.records(gpu),
    )
}

fn generic_matrices(records: &[InstanceData], config: Config, phase: &str) {
    let wall = Mat4::from_scale_rotation_translation(
        Vec3::new(40.0, 40.0, 1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, -0.5),
    )
    .to_cols_array_2d();
    let generic = Mat4::from_scale_rotation_translation(
        Vec3::new(0.5, 0.5, 0.125),
        Quat::IDENTITY,
        Vec3::new(0.75, 0.0, 0.5),
    )
    .to_cols_array_2d();
    let actual = records
        .iter()
        .map(|record| record.model_matrix)
        .collect::<Vec<_>>();
    for expected in [wall, generic] {
        assert!(
            actual.contains(&expected),
            "{config}/{phase}: actual generic GPU matrices {actual:?}, missing {expected:?}"
        );
    }
}

fn check_gpu_driven_default(gpu: &GpuDevice) {
    let required = acacia_gpu::api::GraphicsFeatures::MULTI_DRAW_INDIRECT
        | acacia_gpu::api::GraphicsFeatures::TEXTURE_BINDING_ARRAY
        | acacia_gpu::api::GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX
        | acacia_gpu::api::GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY;
    if !gpu.features().contains(required) {
        eprintln!("retained-default GPU-driven control: required batch capabilities unavailable");
        return;
    }
    let shaders = shader_library(gpu);
    for config in configs() {
        let mut scene = runtime_scene(gpu, &shaders, config);
        scene
            .world_mut()
            .insert_resource(GpuDrivenUnlitConfig { enabled: true });
        let instances = InstanceProbe::new(gpu, &shaders);
        scene.world_mut().insert_resource(instances.clone());
        scene
            .world_mut()
            .resource_mut::<RenderPipeline>()
            .add_feature(Box::new(InstanceProbeFeature));
        let material = MaterialId(AssetId::new());
        foreground_color(&mut scene, material, Vec3::Y);
        let visible = scene.spawn(
            MeshRenderer3D {
                material,
                casts_shadows: false,
                ..Default::default()
            },
            GlobalTransform3D {
                position: Vec3::new(-0.75, 0.0, 0.25),
                scale: Vec3::new(1.0, 3.0, 0.125),
                ..Default::default()
            },
        );
        scene.world_mut().add_component(
            visible,
            MeshFilter3D {
                mesh: loaded(cube_mesh()),
                lod_meshes: Vec::new(),
            },
        );
        let generic_material = MaterialId(AssetId::new());
        generic_color(&mut scene, generic_material, Vec3::Z);
        let generic = scene.spawn(
            MeshRenderer3D {
                material: generic_material,
                casts_shadows: false,
                ..Default::default()
            },
            GlobalTransform3D {
                position: Vec3::new(0.75, 0.0, 0.5),
                scale: Vec3::new(0.5, 0.5, 0.125),
                ..Default::default()
            },
        );
        scene.world_mut().add_component(
            generic,
            MeshFilter3D {
                mesh: loaded(cube_mesh()),
                lod_meshes: Vec::new(),
            },
        );
        let mut cameras = Vec::new();
        scene
            .world_mut()
            .query_each::<(Entity, &Camera3D), Active, ()>(|(entity, _)| cameras.push(entity));
        assert_eq!(cameras.len(), 1);
        let camera = cameras[0];
        camera_type(&mut scene, camera, CameraRenderType::Overlay);
        let (baseline, generic_baseline, baseline_records) =
            default_samples(&mut scene, gpu, &instances);
        scene
            .world_mut()
            .resource::<FrameTarget>()
            .render_result()
            .unwrap();
        assert!(
            baseline.y > 0.5 && baseline.x < 0.01 && baseline.z < 0.01,
            "{config}: real GPU-driven retained-default positive: {baseline:?}"
        );
        assert!(
            generic_baseline.z > 1.0 && generic_baseline.x < 0.01 && generic_baseline.y < 0.01,
            "{config}: simultaneously visible generic positive: {generic_baseline:?}"
        );
        generic_matrices(&baseline_records, config, "baseline");
        assert!(
            routed_default(&mut scene, visible),
            "{config}: visible unlit must enter an actual GPU batch without a legacy duplicate"
        );
        emitter(
            &mut scene,
            Vec3::Z * 6.0,
            Quat::IDENTITY,
            Vec3::new(4.0, 4.0, 0.1),
            Vec3::Z,
        );
        let entity = probe(&mut scene, ReflectionProbeUpdate::OnDemand, false);
        foreground_color(&mut scene, material, Vec3::X);
        generic_color(&mut scene, generic_material, Vec3::new(1.0, 0.0, 1.0));
        assert!(ReflectionProbe::request_capture(scene.world_mut(), entity));
        let (captured_default, captured_generic, captured_records) =
            default_samples(&mut scene, gpu, &instances);
        scene
            .world_mut()
            .resource::<FrameTarget>()
            .render_result()
            .unwrap();
        let routed_after_capture = routed_default(&mut scene, visible);

        // Save actual default pixels/storage before proving this capture published.
        assert!(
            scene
                .world_mut()
                .set_component_enabled::<MeshRenderer3D>(visible, false)
        );
        reflective_receiver(&mut scene, camera);
        let published = center(&mut scene);
        scene
            .world_mut()
            .resource::<FrameTarget>()
            .render_result()
            .unwrap();
        assert!(
            published.z > 1.0 && published.x < 0.01 && published.y < 0.01,
            "{config}: actual capture publication behind the GPU-driven foreground: {published:?}"
        );
        unchanged(
            captured_default,
            Vec3::X * baseline.y,
            "capture frame freshly draws red GPU foreground",
        );
        generic_matrices(&captured_records, config, "capture");
        unchanged(
            captured_generic,
            Vec3::new(1.0, 0.0, 1.0) * generic_baseline.z,
            "capture frame freshly draws magenta generic receiver",
        );
        assert!(
            routed_after_capture,
            "{config}: capture restores actual GPU-driven route"
        );

        camera_type(&mut scene, camera, CameraRenderType::Overlay);
        assert!(
            scene
                .world_mut()
                .set_component_enabled::<MeshRenderer3D>(visible, true)
        );
        let (red, _, _) = default_samples(&mut scene, gpu, &instances);
        unchanged(
            red,
            Vec3::X * baseline.y,
            "GPU-driven default following publication control",
        );
        foreground_color(&mut scene, material, Vec3::new(1.0, 1.0, 0.0));
        generic_color(&mut scene, generic_material, Vec3::X);
        scene
            .world_mut()
            .resource_mut::<RenderPipeline>()
            .add_feature(Box::new(CaptureError));
        assert!(ReflectionProbe::request_capture(scene.world_mut(), entity));
        let (failed_default, failed_generic, failed_records) =
            default_samples(&mut scene, gpu, &instances);
        let error = scene
            .world_mut()
            .resource::<FrameTarget>()
            .render_result()
            .unwrap_err();
        assert!(
            error.contains("li26_capture_orphan"),
            "{config}: reached recoverable capture error: {error}"
        );
        unchanged(
            failed_default,
            Vec3::new(1.0, 1.0, 0.0) * baseline.y,
            "error frame freshly draws yellow GPU foreground",
        );
        generic_matrices(&failed_records, config, "error");
        unchanged(
            failed_generic,
            Vec3::X * generic_baseline.z,
            "error frame freshly draws red generic receiver",
        );
        assert!(
            routed_default(&mut scene, visible),
            "{config}: error restores actual GPU-driven route"
        );
        assert!(
            scene
                .world_mut()
                .resource_mut::<RenderPipeline>()
                .remove_feature("test::li26_capture_error")
        );
        foreground_color(&mut scene, material, Vec3::new(0.0, 1.0, 1.0));
        generic_color(&mut scene, generic_material, Vec3::Y);
        let (recovered, recovered_generic, recovered_records) =
            default_samples(&mut scene, gpu, &instances);
        unchanged(
            recovered,
            Vec3::new(0.0, 1.0, 1.0) * baseline.y,
            "next ordinary frame freshly draws cyan GPU foreground",
        );
        generic_matrices(&recovered_records, config, "recovery");
        unchanged(
            recovered_generic,
            Vec3::Y * generic_baseline.z,
            "next ordinary frame freshly draws green generic receiver",
        );
        scene
            .world_mut()
            .resource::<FrameTarget>()
            .render_result()
            .unwrap();
        assert!(routed_default(&mut scene, visible));
    }
}

#[test]
fn realtime_capture_preserves_actual_gpu_driven_retained_default() {
    for gpu in [
        acacia_gpu_test_support::linked_gpu(),
        crate::render3d_bindings::render3d::portable_gpu(),
    ]
    .into_iter()
    .flatten()
    {
        check_gpu_driven_default(&gpu);
    }
}

use super::super::reflection_assets;
use super::*;
use acacia_core::engine::ToGlam;
use glam::Quat;

const BEHAVIOR_SCENE: &str = "project://assets/probe-behavior-room.acacianode";

fn constant_data(color: Vec3, validity: f32, sky_visibility: f32) -> ProbeVolumeData {
    acacia_light3d::engine::probe_volume_data_from_samples(
        [2; 3],
        &[ProbeVolumeSample {
            l0: color,
            validity,
            sky_visibility: [sky_visibility, 0.0, 0.0, 0.0],
            ..Default::default()
        }; 8],
    )
    .unwrap()
}

fn behavior_key(index: usize) -> String {
    ProbeVolumeData::baked_path(
        std::path::Path::new(BEHAVIOR_SCENE),
        format!("6d20fd8e-42db-4da9-8f55-{index:012x}").parse().unwrap(),
    )
    .to_string_lossy()
    .into_owned()
}

fn load_behavior_data(
    scene: &mut LitScene,
    data: &[ProbeVolumeData],
) -> (acacia_core::AssetId, Vec<acacia_loader::Handle<ProbeVolumeData>>) {
    let keys: Vec<_> = (0..data.len()).map(behavior_key).collect();
    let payloads: Vec<_> = data
        .iter()
        .map(ProbeVolumeData::encode)
        .collect::<Result<_, _>>()
        .unwrap();
    let (id, handles) =
        reflection_assets::packed_assets::<ProbeVolumeData>(scene, BEHAVIOR_SCENE, &keys, &payloads, 19);
    for (handle, expected) in handles.iter().zip(data) {
        assert_eq!(handle.get().as_deref(), Some(expected));
    }
    (id, handles)
}

fn attach_source(
    scene: &mut LitScene,
    entity: acacia_ecs::Entity,
    scene_id: Option<acacia_core::AssetId>,
    index: usize,
) {
    NodeInstanceSource::register(scene.world_mut());
    scene.world_mut().add_component(
        entity,
        NodeInstanceSource {
            asset_id: scene_id,
            source_path: if scene_id.is_some() {
                String::new()
            } else {
                BEHAVIOR_SCENE.into()
            },
            source_node: format!("6d20fd8e-42db-4da9-8f55-{index:012x}").parse().unwrap(),
            instance_root: entity,
        },
    );
}

fn change_data(scene: &mut LitScene, entity: acacia_ecs::Entity, index: usize) {
    scene
        .world_mut()
        .get_component_mut::<NodeInstanceSource>(entity)
        .unwrap()
        .source_node = format!("6d20fd8e-42db-4da9-8f55-{index:012x}").parse().unwrap();
}

fn volume(priority: i32) -> ProbeVolume {
    let mut volume = ProbeVolume::default()
        .with_blend_distance(0.0)
        .unwrap()
        .with_priority(priority);
    acacia_light3d::engine::set_probe_volume_size(&mut volume, Vec3::splat(8.0)).unwrap();
    acacia_light3d::engine::set_probe_volume_spacing(&mut volume, 8.0).unwrap();
    volume
}

fn set_sky(scene: &mut LitScene, gpu: &GpuDevice, color: Vec3) {
    let mut environment = scene
        .world_mut()
        .remove_resource::<EnvironmentLighting>()
        .unwrap_or_else(|| crate::lighting::fixture::reflection_sky(gpu, Vec3::ZERO));
    let mut sh = [[0.0f32; 4]; 9];
    sh[0] = color.extend(0.0).to_array();
    gpu.write_buffer(&environment.sh, 0, bytemuck::cast_slice(&sh)).unwrap();
    environment.version = environment.version.wrapping_add(1);
    scene.world_mut().insert_resource(environment);
}

fn expect_diffuse(scene: &mut LitScene, physical: Vec3, context: &str) -> f32 {
    let frame = scene.render();
    let got = frame.pixel(frame.width / 2, frame.height / 2);
    let expected = physical * 0.96 * frame.pre_exposure;
    assert!(
        (got - expected).abs().max_element() < 0.012,
        "{context}: got {got:?}, expected {expected:?}"
    );
    println!("li33 {context}: physical diffuse reached");
    frame.pre_exposure
}

fn check_blending(gpu: &GpuDevice, role: &str) {
    let shaders = shader_library(gpu);
    for config in configs().filter(|config| config.samples == 1 && config.scale == 1.0) {
        let mut scene = LitScene::new(gpu, &shaders, config);
        scene.paint(PbrMaterial::default());
        let sky = Vec3::new(0.25, 0.5, 0.75);
        let red = Vec3::new(2.0, 0.0, 0.0);
        let blue = Vec3::new(0.0, 0.0, 4.0);
        let green = Vec3::new(0.0, 3.0, 0.0);
        let fresh = Vec3::new(0.1, 0.7, 1.3);
        let mut data = vec![
            constant_data(red, 1.0, 0.0),
            constant_data(red, 0.5, 0.25),
            constant_data(red, 0.0, 0.0),
            constant_data(blue, 0.25, 0.0),
            constant_data(blue, 0.75, 0.0),
            constant_data(red, 0.25, 0.0),
            constant_data(green, 1.0, 0.0),
        ];
        let mut invalid = data[0].rgba16_float().to_vec();
        invalid[0] = 0x7c00;
        data.push(ProbeVolumeData::new([2; 3], invalid).unwrap());
        data.push(constant_data(fresh, 1.0, 0.0));
        let (id, _handles) = load_behavior_data(&mut scene, &data);
        set_sky(&mut scene, gpu, sky);
        expect_diffuse(&mut scene, sky, &format!("{role} {config} no-volume sky"));
        let a = scene.spawn(volume(5), WorldTransform3D::default());
        attach_source(&mut scene, a, Some(id), 0);
        expect_diffuse(&mut scene, red, "full baked replacement");
        change_data(&mut scene, a, 1);
        expect_diffuse(
            &mut scene,
            red * 0.5 + sky * 0.625,
            "validity and directional sky visibility exactly once",
        );
        change_data(&mut scene, a, 2);
        expect_diffuse(&mut scene, sky, "zero validity keeps ordinary sky");
        let environment = scene.world_mut().remove_resource::<EnvironmentLighting>().unwrap();
        expect_diffuse(&mut scene, Vec3::ZERO, "zero validity without sky is black");
        change_data(&mut scene, a, 0);
        assert!(scene.world_mut().get_resource::<EnvironmentLighting>().is_none());
        expect_diffuse(&mut scene, red, "standalone volume without an environment");
        scene.world_mut().insert_resource(environment);
        change_data(&mut scene, a, 7);
        expect_diffuse(
            &mut scene,
            sky,
            "nonfinite same-shape data withdraws old publication to positive sky",
        );
        change_data(&mut scene, a, 8);
        expect_diffuse(&mut scene, fresh, "fresh recovery after data rejection");
        change_data(&mut scene, a, 99);
        expect_diffuse(
            &mut scene,
            sky,
            "missing catalog key withdraws old publication to positive sky",
        );
        change_data(&mut scene, a, 8);
        expect_diffuse(&mut scene, fresh, "fresh recovery after missing data");
        change_data(&mut scene, a, 5);
        let b = scene.spawn(volume(5), WorldTransform3D::default());
        attach_source(&mut scene, b, Some(id), 3);
        let c = scene.spawn(volume(0), WorldTransform3D::default());
        attach_source(&mut scene, c, Some(id), 6);
        expect_diffuse(
            &mut scene,
            red * 0.25 + blue * 0.25 + green * 0.5,
            "equal-priority partial coverage leaves lower-priority remainder",
        );
        change_data(&mut scene, a, 0);
        change_data(&mut scene, b, 4);
        expect_diffuse(
            &mut scene,
            (red + blue * 0.75) / 1.75,
            "equal-priority saturation normalizes without double coverage",
        );
        scene.despawn(b);
        change_data(&mut scene, a, 5);
        expect_diffuse(
            &mut scene,
            red * 0.25 + green * 0.75,
            "lower-priority remaining coverage",
        );
        scene
            .world_mut()
            .get_component_mut::<ProbeVolume>(a)
            .unwrap()
            .set_priority(-1);
        expect_diffuse(&mut scene, green, "signed priorities reorder actual volume rows");
        scene.despawn(c);
        change_data(&mut scene, a, 1);
        expect_diffuse(
            &mut scene,
            red * 0.5 + sky * 0.625,
            "remaining coverage returns to current sky",
        );
        let changed_sky = Vec3::new(0.8, 0.2, 0.1);
        set_sky(&mut scene, gpu, changed_sky);
        expect_diffuse(
            &mut scene,
            red * 0.5 + changed_sky * 0.625,
            "sky change updates visibility while baked static light stays fixed",
        );
        scene.despawn(a);
        expect_diffuse(&mut scene, changed_sky, "final removal restores ordinary sky");
    }
}

#[test]
fn probe_volume_validity_priority_sky_and_rejection_recover_without_stale_publication() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        check_blending(&gpu, "native");
    }
    if let Some(gpu) = acacia_shader_test_support::portable_gpu() {
        check_blending(&gpu, "portable");
    }
}

fn check_spatial(gpu: &GpuDevice, role: &str) {
    let shaders = shader_library(gpu);
    for config in configs().filter(|config| config.samples == 1 && config.scale == 1.0) {
        let mut scene = LitScene::new(gpu, &shaders, config);
        // The field oracle uses unjittered pixel-center world coordinates.
        scene.without_temporal_accumulation();
        scene.paint(PbrMaterial::default());
        let sky = Vec3::new(0.2, 0.4, 0.6);
        set_sky(&mut scene, gpu, sky);
        // Explicit x-fastest corner values; the oracle below evaluates a continuous field.
        let linear: Vec<_> = [
            Vec3::new(1.0, 0.5, 0.25),
            Vec3::new(3.0, 0.75, 0.75),
            Vec3::new(1.5, 2.0, 1.0),
            Vec3::new(4.25, 2.25, 1.5),
            Vec3::new(2.0, 1.0, 2.25),
            Vec3::new(4.0, 1.25, 3.0),
            Vec3::new(2.5, 3.0, 3.0),
            Vec3::new(5.25, 3.25, 4.25),
        ]
        .into_iter()
        .map(|l0| ProbeVolumeSample {
            l0,
            l1: [Vec3::ZERO, Vec3::ZERO, Vec3::new(0.3, 0.1, 0.2)],
            validity: 1.0,
            ..Default::default()
        })
        .collect();
        let masked: Vec<_> = (0..8)
            .map(|index| ProbeVolumeSample {
                l0: if index & 1 == 0 {
                    Vec3::new(2.0, 0.0, 0.0)
                } else {
                    Vec3::new(0.0, 4.0, 0.0)
                },
                validity: if index & 1 == 0 { 1.0 } else { 0.0 },
                ..Default::default()
            })
            .collect();
        let normal = ProbeVolumeSample {
            l0: Vec3::new(0.4, 0.8, 1.2),
            l1: [Vec3::new(0.2, -0.1, 0.3), Vec3::ZERO, Vec3::new(0.5, 0.2, -0.2)],
            validity: 1.0,
            ..Default::default()
        };
        let data = [
            acacia_light3d::engine::probe_volume_data_from_samples([2; 3], &linear).unwrap(),
            acacia_light3d::engine::probe_volume_data_from_samples([2; 3], &masked).unwrap(),
            constant_data(Vec3::new(0.0, 0.0, 2.0), 1.0, 0.0),
            acacia_light3d::engine::probe_volume_data_from_samples([2; 3], &[normal; 8]).unwrap(),
        ];
        let (id, _handles) = load_behavior_data(&mut scene, &data);
        let mut initial_volume = ProbeVolume::default().with_blend_distance(0.0).unwrap();
        acacia_light3d::engine::set_probe_volume_size(&mut initial_volume, Vec3::splat(4.0)).unwrap();
        acacia_light3d::engine::set_probe_volume_spacing(&mut initial_volume, 4.0).unwrap();
        let entity = scene.spawn(initial_volume, WorldTransform3D::default());
        attach_source(&mut scene, entity, Some(id), 0);
        for (masked, z_shift) in [(false, 0.0), (false, 0.75), (true, 0.0)] {
            change_data(&mut scene, entity, usize::from(masked));
            let mut global = scene.world_mut().get_component_mut::<WorldTransform3D>(entity).unwrap();
            let pos = Vec3::new(global.position().x, global.position().y, z_shift);
            *global =
                acacia_ecs::engine::world_transform_3d(pos, global.rotation().to_glam(), global.scale().to_glam());
            let frame = scene.render();
            for y in [12, 32, 52] {
                for x in [16, 32, 48] {
                    let point = crate::lighting::direct::scene::wall_point(x, y, frame.width, frame.height);
                    let fraction = (point - Vec3::new(0.0, 0.0, z_shift) + Vec3::splat(2.0)) / 4.0;
                    assert!(fraction.min_element() > 0.0 && fraction.max_element() < 1.0);
                    let [fx, fy, fz] = fraction.to_array();
                    let physical = if masked {
                        Vec3::new(2.0, 0.0, 0.0) * (1.0 - fx) + sky * fx
                    } else {
                        Vec3::new(
                            1.0 + 2.0 * fx + 0.5 * fy + fz + 0.75 * fx * fy,
                            0.5 + 0.25 * fx + 1.5 * fy + 0.5 * fz + 0.5 * fy * fz,
                            0.25 + 0.5 * fx + 0.75 * fy + 2.0 * fz + 0.25 * fx * fz + 0.5 * fx * fy * fz,
                        ) + Vec3::new(0.3, 0.1, 0.2)
                    };
                    let got = frame.pixel(x, y);
                    let expected = physical * 0.96 * frame.pre_exposure;
                    assert!(
                        (got - expected).abs().max_element() < 0.012,
                        "{role} {config} ({x},{y}) z_shift={z_shift} masked={masked}: {got:?} != {expected:?}"
                    );
                }
            }
        }
        {
            let mut volume = scene.world_mut().get_component_mut::<ProbeVolume>(entity).unwrap();
            acacia_light3d::engine::set_probe_volume_size(&mut volume, Vec3::new(2.0, 8.0, 8.0)).unwrap();
            acacia_light3d::engine::set_probe_volume_spacing(&mut volume, 8.0).unwrap();
            volume.set_blend_distance(1.0).unwrap();
        }
        change_data(&mut scene, entity, 2);
        let frame = scene.render();
        for x in [16, 32, 63] {
            let point = crate::lighting::direct::scene::wall_point(x, frame.height / 2, frame.width, frame.height);
            let coverage = (1.0 - point.x.abs()).clamp(0.0, 1.0);
            let physical = Vec3::new(0.0, 0.0, 2.0) * coverage + sky * (1.0 - coverage);
            assert!(
                (frame.pixel(x, frame.height / 2) - physical * 0.96 * frame.pre_exposure)
                    .abs()
                    .max_element()
                    < 0.012,
                "{role} {config}: actual per-pixel boundary fade at x={x}"
            );
        }
        scene.despawn(entity);
        let rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        scene.orient_receiver(rotation, u32::MAX);
        let mut rotated = volume(0);
        acacia_light3d::engine::set_probe_volume_size(&mut rotated, Vec3::new(4.0, 8.0, 2.0)).unwrap();
        let entity = scene.spawn(
            rotated,
            acacia_ecs::engine::world_transform_3d(Vec3::new(0.25, 0.0, 0.0), rotation, Vec3::new(0.01, 7.0, 2.0)),
        );
        attach_source(&mut scene, entity, Some(id), 3);
        let before_exposure = expect_diffuse(
            &mut scene,
            Vec3::new(0.6, 0.7, 1.5),
            "rotated volume uses world normal SH and ignores node scale",
        );
        let mut global = scene.world_mut().get_component_mut::<WorldTransform3D>(entity).unwrap();
        *global = acacia_ecs::engine::world_transform_3d(
            Vec3::new(100.0, 0.0, 0.0),
            global.rotation().to_glam(),
            global.scale().to_glam(),
        );
        expect_diffuse(&mut scene, sky, "outside transformed box falls back to sky");
        let mut global = scene.world_mut().get_component_mut::<WorldTransform3D>(entity).unwrap();
        *global = acacia_ecs::engine::world_transform_3d(
            Vec3::new(0.25, 0.0, 0.0),
            global.rotation().to_glam(),
            global.scale().to_glam(),
        );
        scene.set_exposure(2.0);
        let after_exposure = expect_diffuse(
            &mut scene,
            Vec3::new(0.6, 0.7, 1.5),
            "transformed recovery applies exposure once",
        );
        assert!(
            (after_exposure - before_exposure * 0.25).abs() < 1e-6,
            "actual EV+2 must change the producing pre-exposure by one quarter"
        );
        println!("li33 spatial {role} {config}: all independent spatial controls reached");
    }
}

#[test]
fn probe_volume_trilinear_validity_boundary_and_world_sh_follow_transformed_boxes() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        check_spatial(&gpu, "native");
    }
    if let Some(gpu) = acacia_shader_test_support::portable_gpu() {
        check_spatial(&gpu, "portable");
    }
}

fn check_cold_arrival(gpu: &GpuDevice, role: &str) {
    let shaders = shader_library(gpu);
    for config in configs().filter(|config| config.samples == 1 && config.scale == 1.0) {
        let mut scene = LitScene::new(gpu, &shaders, config);
        scene.paint(PbrMaterial::default());
        let sky = Vec3::new(0.2, 0.4, 0.6);
        set_sky(&mut scene, gpu, sky);
        let entity = scene.spawn(volume(0), WorldTransform3D::default());
        attach_source(&mut scene, entity, None, 0);
        expect_diffuse(&mut scene, sky, "cold missing catalog uses ordinary sky");
        let physical = Vec3::new(1.0, 0.25, 0.125);
        let data = constant_data(physical, 1.0, 0.0);
        let id = reflection_assets::install_packed_assets::<ProbeVolumeData>(
            &mut scene,
            BEHAVIOR_SCENE,
            &[behavior_key(0)],
            &[data.encode().unwrap()],
            19,
        );
        {
            let mut source = scene
                .world_mut()
                .get_component_mut::<NodeInstanceSource>(entity)
                .unwrap();
            source.asset_id = Some(id);
            source.source_path.clear();
        }
        // No test load_key or retained typed handle: runtime prepare owns cold loading.
        // The deadline only catches a load that never arrives: while the whole
        // suite shares one GPU, a frame can take seconds.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let mut frames = 0;
        loop {
            let frame = scene.render();
            frames += 1;
            let got = frame.pixel(frame.width / 2, frame.height / 2);
            let expected = physical * 0.96 * frame.pre_exposure;
            if (got - expected).abs().max_element() < 0.012 {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "{role} {config}: cold load never published baked diffuse in {frames} frames, got {got:?}, expected {expected:?}"
            );
        }
        println!(
            "li33 cold {role} {config}: actual runtime load arrived after {frames} frames without a test-held typed handle"
        );
        scene.despawn(entity);
        expect_diffuse(&mut scene, sky, "cold-loaded volume removal returns to sky");
    }
}

#[test]
fn probe_volume_initial_missing_asset_arrives_through_runtime_cold_loading() {
    if let Some(gpu) = acacia_gpu_test_support::linked_gpu() {
        check_cold_arrival(&gpu, "native");
    }
    if let Some(gpu) = acacia_shader_test_support::portable_gpu() {
        check_cold_arrival(&gpu, "portable");
    }
}

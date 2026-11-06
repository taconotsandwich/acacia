use super::*;
use acacia_light3d::{PREFILTER_BASE_SIZE, PREFILTER_MIP_COUNT};
use acacia_material::{ReflectionBakeError, ReflectionBakeEvent, ReflectionBakeRequests};
use std::sync::mpsc::TryRecvError;

fn request(scene: &mut LitScene, entity: Entity) -> acacia_material::ReflectionBakeTicket {
    if scene
        .world_mut()
        .get_resource::<ReflectionBakeRequests>()
        .is_none()
    {
        scene
            .world_mut()
            .insert_resource(ReflectionBakeRequests::default());
    }
    scene
        .world_mut()
        .resource_mut::<ReflectionBakeRequests>()
        .request(entity)
        .unwrap()
}

fn check_editor_bake(gpu: &GpuDevice) {
    let shaders = shader_library(gpu);
    for config in configs() {
        let mut scene = runtime_scene(gpu, &shaders, config);
        emitter(
            &mut scene,
            Vec3::Z * 6.0,
            Quat::IDENTITY,
            Vec3::new(2.0, 2.0, 0.1),
            Vec3::Z,
        );
        for _ in 0..32 {
            let entity = probe(&mut scene, ReflectionProbeUpdate::OnDemand, true);
            scene
                .world_mut()
                .get_component_mut::<ReflectionProbe>(entity)
                .unwrap()
                .importance = 10;
        }
        let entity = scene.spawn(
            ReflectionProbe {
                mode: ReflectionProbeMode::Baked,
                update: ReflectionProbeUpdate::OnDemand,
                importance: -10,
                culling_mask: 2,
                ..Default::default()
            },
            GlobalTransform3D::default(),
        );
        assert!(
            center(&mut scene).max_element() < 0.0001,
            "{config}: hidden emitter positive setup"
        );
        let ticket = request(&mut scene, entity);
        let mut data = None;
        let mut faces = 0;
        for frame in 0..32 {
            scene.render();
            loop {
                match ticket.events.try_recv() {
                    Ok(ReflectionBakeEvent::FacesCompleted(count)) => {
                        assert!(count >= faces && count <= 6);
                        faces = count;
                    }
                    Ok(ReflectionBakeEvent::Finished(Ok(result))) => {
                        assert!(
                            frame >= 6,
                            "publication requires all six successful faces and readback"
                        );
                        data = Some(result);
                        break;
                    }
                    Ok(ReflectionBakeEvent::Finished(Err(error))) => panic!("{config}: {error:?}"),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => panic!("{config}: missing terminal result"),
                }
            }
            if data.is_some() {
                break;
            }
        }
        let data = data.expect("explicit baked probe outside the runtime 32 slots must finish");
        assert_eq!(faces, 6);
        assert_eq!(data.face_size(), PREFILTER_BASE_SIZE);
        assert_eq!(data.mip_count(), PREFILTER_MIP_COUNT);
        let side = PREFILTER_BASE_SIZE as usize;
        let offset = (4 * side * side + side / 2 * side + side / 2) * 4;
        let pixel = &data.rgba16_float()[offset..offset + 4];
        let pixel = pixel
            .iter()
            .map(|&value| half::f16::from_bits(value).to_f32())
            .collect::<Vec<_>>();
        assert!(
            pixel[2] > 1.0 && pixel[0] < 0.01 && pixel[1] < 0.01,
            "{config}: the readback is the actual filtered +Z blue emitter: {pixel:?}"
        );
        assert!(
            data.rgba16_float()
                .iter()
                .all(|&value| half::f16::from_bits(value).is_finite())
        );
        assert_eq!(
            scene
                .world_mut()
                .get_component::<ReflectionProbe>(entity)
                .unwrap()
                .mode,
            ReflectionProbeMode::Baked
        );

        let cancelled = request(&mut scene, entity);
        scene.render();
        cancelled.cancel();
        scene.render();
        let events: Vec<_> = cancelled.events.try_iter().collect();
        assert!(
            events
                .iter()
                .any(|event| matches!(event, ReflectionBakeEvent::FacesCompleted(1)))
        );
        assert!(events.iter().any(|event| matches!(
            event,
            ReflectionBakeEvent::Finished(Err(ReflectionBakeError::Cancelled))
        )));
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, ReflectionBakeEvent::Finished(Ok(_)))),
            "cancelled capture publishes no partial image"
        );
    }
}

#[test]
fn explicit_editor_reflection_bake_reads_all_faces_outside_runtime_slots_and_cancels_without_partial_data()
 {
    let mut adapters = 0;
    for gpu in [
        acacia_gpu_test_support::linked_gpu(),
        crate::render3d_bindings::render3d::portable_gpu(),
    ]
    .into_iter()
    .flatten()
    {
        adapters += 1;
        check_editor_bake(&gpu);
    }
    assert!(
        adapters > 0,
        "the owning GPU test requires an actual adapter"
    );
}

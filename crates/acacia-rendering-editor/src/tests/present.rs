use super::*;

#[test]
fn gpu_presenter_present_propagates_missing_frame_target_error() {
    let temp = tempfile::tempdir().unwrap();
    let ring = FrameRing::create(
        &temp.path().join("present.ring"),
        acacia_editor_play::FrameDescriptor::new(1, 16, 16).unwrap(),
        FrameStorage::Memory,
    )
    .unwrap();
    let mut world = World::new();
    world.insert_resource(Presenter {
        ring: Arc::new(ring),
        slots: None,
        drawn: false,
    });
    let error = GPU_PRESENTER.present(&mut world).unwrap_err();
    assert!(error.to_string().contains("no frame target"), "{error}");
}

#[test]
fn gpu_slots_import_rejects_mismatched_shared_memory_count() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let ring = Arc::new(
        FrameRing::create(
            &temp.path().join("slots.ring"),
            acacia_editor_play::FrameDescriptor::new(1, 16, 16).unwrap(),
            FrameStorage::Memory,
        )
        .unwrap(),
    );
    let err = match GpuSlots::import(
        &gpu,
        &ring,
        Some(SharedFrameSlots {
            descriptor: ring.descriptor(),
            memories: Vec::new(),
        }),
    ) {
        Ok(_) => panic!("mismatched memory count must fail"),
        Err(err) => err,
    };
    assert!(
        matches!(err, PlayError::FramesNotShared(ref message) if message.contains("0 textures")),
        "{err}"
    );
}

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

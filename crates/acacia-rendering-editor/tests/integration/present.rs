use acacia_editor_play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_editor_runtime::test_support::{present_target, two_root_world, write_test_manifest};
use acacia_paths::AcaciaPaths;

#[test]
fn a_present_target_without_rendering_enters_and_steps_without_graphics() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    std::fs::create_dir_all(&project).unwrap();
    write_test_manifest(&project, &[], "");
    let world = two_root_world();
    let (ring, present) = present_target(temp.path(), 1, 64, 48, 1.0);
    let mut backend = RuntimePlayBackend::new(&[])
        .with_user_paths(AcaciaPaths::from_root(temp.path().join("user")));
    backend.set_present(present).unwrap();
    assert_eq!(backend.enter(&world, &project).unwrap().frame, 0);
    assert_eq!(backend.step(3).unwrap().frame, 3);
    assert_eq!(ring.newest_sequence(), 0);

    // A paused Game View can replace its target without drawing or ticking.
    let (resized, present) = present_target(temp.path(), 2, 96, 64, 2.0);
    backend.set_present(present).unwrap();
    assert_eq!(backend.step(0).unwrap().frame, 3);
    assert_eq!(resized.newest_sequence(), 0);
    let session_world = backend.play_session().unwrap().world();
    assert!(
        session_world
            .get_resource::<acacia_gpu::GpuDevice>()
            .is_none()
    );
    assert!(
        session_world
            .get_resource::<acacia_gpu::TextureStore>()
            .is_none()
    );
    assert!(
        session_world
            .get_resource::<acacia_render::frame_target::FrameTarget>()
            .is_none()
    );

    let output = temp.path().join("frame.png");
    let error = backend
        .render_frame(&world, &project, 96, 64, &output)
        .unwrap_err();
    assert!(error.to_string().contains("acacia-rendering"), "{error}");
    assert!(!output.exists());
    assert_eq!(backend.step(1).unwrap().frame, 4);
    assert_eq!(resized.newest_sequence(), 0);
    backend.exit().unwrap();
    assert!(backend.play_session().is_none());
}

use super::*;
use acacia_editor_play::frame_ring::{FrameRing, FrameStorage};
use acacia_editor_play::{FrameDescriptor, PresentTarget};
use acacia_gpu::test_helpers::{GpuRequirement, gpu_requirement, gpu_test_adapter_policy};

/// A project with `packages` whose authored adapter policy is the one the
/// test run asks for, so the session draws on the adapter under test.
fn presenting_project(root: &Path, packages: &[&str]) -> std::path::PathBuf {
    let project = root.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let software_adapter = match gpu_test_adapter_policy() {
        acacia_gpu::SoftwareAdapterPolicy::Forbid => "forbid",
        acacia_gpu::SoftwareAdapterPolicy::Require => "require",
        // No authored allow exists; a test build replaces forbid with the env policy.
        acacia_gpu::SoftwareAdapterPolicy::Allow => "forbid",
    };
    write_test_manifest(
        &project,
        packages,
        &format!("[graphics]\nsoftware_adapter = \"{software_adapter}\"\n"),
    );
    project
}

/// A ring the Game View would show, and the target that names it.
fn present_target(
    root: &Path,
    generation: u64,
    width: u32,
    height: u32,
    scale: f64,
) -> (FrameRing, PresentTarget) {
    let ring_path = root.join(format!("game-{generation}.ring"));
    let ring = FrameRing::create(
        &ring_path,
        FrameDescriptor::new(generation, width, height).unwrap(),
        FrameStorage::Memory,
    )
    .unwrap();
    let target = PresentTarget {
        ring_path,
        descriptor: ring.descriptor(),
        scale,
    };
    (ring, target)
}

/// Enter Play, or report that this machine has no GPU to present with when
/// the run lets a GPU test pass without one.
fn enter_presenting(
    backend: &mut RuntimePlayBackend,
    project: &Path,
    install: impl FnOnce(&mut App) -> Result<(), PlayError>,
) -> bool {
    match backend.enter_with(&two_root_world(), project, install) {
        Ok(_) => true,
        Err(error) if skip_if_no_gpu(&error) => {
            eprintln!("skip: {error}");
            false
        }
        Err(error) => panic!("enter play: {error}"),
    }
}

fn skip_if_no_gpu(error: &PlayError) -> bool {
    error.to_string().contains("no GPU adapter") && gpu_requirement() == GpuRequirement::Optional
}

#[test]
fn a_present_target_without_rendering_enters_and_steps_without_graphics() {
    let temp = tempfile::tempdir().unwrap();
    let project = presenting_project(temp.path(), &[]);
    let world = two_root_world();
    let (ring, present) = present_target(temp.path(), 1, 64, 48, 1.0);
    let mut backend =
        RuntimePlayBackend::new().with_user_paths(AcaciaPaths::from_root(temp.path().join("user")));
    backend.set_present(present).unwrap();
    assert_eq!(backend.enter(&world, &project).unwrap().frame, 0);
    assert_eq!(backend.step(3).unwrap().frame, 3);
    assert_eq!(ring.newest_sequence(), 0);

    // A paused Game View can replace its target without drawing or ticking.
    let (resized, present) = present_target(temp.path(), 2, 96, 64, 2.0);
    backend.set_present(present).unwrap();
    assert_eq!(backend.step(0).unwrap().frame, 3);
    assert_eq!(resized.newest_sequence(), 0);
    let session_world = &backend.session.as_ref().unwrap().app.world;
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
    assert!(backend.session.is_none());
}

#[cfg(feature = "editor-package-acacia-window")]
mod screen {
    use super::*;
    use acacia_window::WindowState;

    /// The window as a game system sees it during a frame.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct SeenWindow {
        width: u32,
        height: u32,
        scale_factor: f64,
        resized: bool,
    }

    #[derive(Default)]
    struct SeenWindows(Vec<SeenWindow>);

    impl acacia_ecs::Resource for SeenWindows {}

    fn see_window(world: &mut acacia_ecs::World) {
        let seen = {
            let state = world.resource::<WindowState>();
            SeenWindow {
                width: state.width,
                height: state.height,
                scale_factor: state.scale_factor,
                resized: state.resized,
            }
        };
        world.resource_mut::<SeenWindows>().0.push(seen);
    }

    /// Tick one frame and return what the game saw of its window in it.
    fn step_and_see(backend: &mut RuntimePlayBackend) -> SeenWindow {
        backend.step(1).unwrap();
        let world = &mut backend.session.as_mut().unwrap().app.world;
        let seen = std::mem::take(&mut world.resource_mut::<SeenWindows>().0);
        assert_eq!(seen.len(), 1, "one step ticks one frame: {seen:?}");
        seen[0]
    }

    fn screen_size(backend: &RuntimePlayBackend) -> acacia_render::ScreenSize {
        *backend
            .session
            .as_ref()
            .unwrap()
            .app
            .world
            .resource::<acacia_render::ScreenSize>()
    }

    #[test]
    fn presenting_play_reports_the_present_targets_screen_to_the_game() {
        let temp = tempfile::tempdir().unwrap();
        let project = presenting_project(temp.path(), &["acacia-rendering", "acacia-window"]);
        let (_ring, present) = present_target(temp.path(), 1, 64, 48, 2.0);
        let mut backend = RuntimePlayBackend::new()
            .with_user_paths(AcaciaPaths::from_root(temp.path().join("user")));
        // The Game View's own size is not the frame size: the ring is.
        backend
            .set_viewport(PlayViewport {
                width: 640,
                height: 360,
                scale_factor: 1.0,
                focused: true,
            })
            .unwrap();
        backend.set_present(present).unwrap();
        if !enter_presenting(&mut backend, &project, |app| {
            app.add_resource(SeenWindows::default());
            app.add_exclusive_system(acacia_ecs::Phase::Update, see_window);
            Ok(())
        }) {
            return;
        }

        assert_eq!(
            step_and_see(&mut backend),
            SeenWindow {
                width: 64,
                height: 48,
                scale_factor: 2.0,
                resized: true,
            },
            "the first frame sees the screen the present target set"
        );
        assert_eq!(
            screen_size(&backend),
            acacia_render::ScreenSize {
                width: 64,
                height: 48,
            }
        );
        assert!(!step_and_see(&mut backend).resized);

        let (_resized_ring, resized) = present_target(temp.path(), 2, 96, 64, 2.0);
        backend.set_present(resized).unwrap();
        assert_eq!(
            step_and_see(&mut backend),
            SeenWindow {
                width: 96,
                height: 64,
                scale_factor: 2.0,
                resized: true,
            },
            "a new present target reaches the game as a resize"
        );
        assert_eq!(
            screen_size(&backend),
            acacia_render::ScreenSize {
                width: 96,
                height: 64,
            }
        );
        assert!(!step_and_see(&mut backend).resized);
        backend.exit().unwrap();
    }

    #[test]
    fn a_present_target_with_a_stride_different_from_its_ring_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let project = presenting_project(temp.path(), &["acacia-rendering", "acacia-window"]);
        let (_ring, present) = present_target(temp.path(), 1, 64, 48, 1.0);
        let mut backend = RuntimePlayBackend::new()
            .with_user_paths(AcaciaPaths::from_root(temp.path().join("user")));
        backend.set_present(present).unwrap();
        if !enter_presenting(&mut backend, &project, |_| Ok(())) {
            return;
        }
        let (ring, present) = present_target(temp.path(), 2, 96, 64, 1.0);
        let mut wire = serde_json::to_value(present).unwrap();
        wire["row_stride"] = serde_json::json!(ring.row_stride() + 256);
        let present = serde_json::from_value(wire).unwrap();
        assert!(
            backend.set_present(present).is_err(),
            "the child accepted a target with a different stride from its ring"
        );
        backend.exit().unwrap();
    }

    #[test]
    fn resizing_before_the_first_update_presents_without_ticking() {
        let temp = tempfile::tempdir().unwrap();
        let project = presenting_project(temp.path(), &["acacia-rendering", "acacia-window"]);
        let (_ring, present) = present_target(temp.path(), 1, 64, 48, 1.0);
        let mut backend = RuntimePlayBackend::new()
            .with_user_paths(AcaciaPaths::from_root(temp.path().join("user")));
        backend.set_present(present).unwrap();
        if !enter_presenting(&mut backend, &project, |app| {
            app.add_resource(SeenWindows::default());
            app.add_exclusive_system(acacia_ecs::Phase::Update, see_window);
            Ok(())
        }) {
            return;
        }
        let (resized, present) = present_target(temp.path(), 2, 96, 64, 1.0);
        backend.set_present(present).unwrap();
        assert!(
            resized.newest_sequence() > 0,
            "the resize presented no frame"
        );
        assert_eq!(backend.step(0).unwrap().frame, 0);
        assert!(
            backend
                .session
                .as_ref()
                .unwrap()
                .app
                .world
                .resource::<SeenWindows>()
                .0
                .is_empty()
        );
        backend.exit().unwrap();
    }

    #[test]
    fn a_new_present_target_shows_the_current_frame_without_ticking_the_game() {
        let temp = tempfile::tempdir().unwrap();
        let project = presenting_project(temp.path(), &["acacia-rendering", "acacia-window"]);
        let (_ring, present) = present_target(temp.path(), 1, 64, 48, 1.0);
        let mut backend = RuntimePlayBackend::new()
            .with_user_paths(AcaciaPaths::from_root(temp.path().join("user")));
        backend.set_present(present).unwrap();
        if !enter_presenting(&mut backend, &project, |app| {
            app.add_resource(SeenWindows::default());
            app.add_exclusive_system(acacia_ecs::Phase::Update, see_window);
            Ok(())
        }) {
            return;
        }
        step_and_see(&mut backend);

        let mut rings = Vec::new();
        for (generation, scale) in [(2, 1.0), (3, 2.0)] {
            let (ring, present) = present_target(temp.path(), generation, 96, 64, scale);
            backend.set_present(present).unwrap();
            assert!(
                ring.newest_sequence() > 0,
                "a new present target at 96x64 @ {scale} shows no frame"
            );
            assert_eq!(
                backend.step(0).unwrap().frame,
                1,
                "a new present target advanced the game"
            );
            let world = &backend.session.as_ref().unwrap().app.world;
            assert!(
                world.resource::<SeenWindows>().0.is_empty(),
                "a new present target ran the game's update"
            );
            rings.push(ring);
        }
        assert_eq!(
            step_and_see(&mut backend),
            SeenWindow {
                width: 96,
                height: 64,
                scale_factor: 2.0,
                resized: true,
            },
            "the next frame still sees the resize"
        );
        backend.exit().unwrap();
    }
}

#[cfg(feature = "editor-package-acacia-audio")]
#[test]
fn presenting_play_advances_dsp_time_across_frames() {
    let _turn = audio_output_turn();
    let temp = tempfile::tempdir().unwrap();
    let project = presenting_project(temp.path(), &["acacia-rendering", "acacia-audio"]);
    let (ring, present) = present_target(temp.path(), 1, 32, 24, 1.0);
    let mut backend =
        RuntimePlayBackend::new().with_user_paths(AcaciaPaths::from_root(temp.path().join("user")));
    backend.set_present(present).unwrap();
    if !enter_presenting(&mut backend, &project, |_| Ok(())) {
        return;
    }
    let clock = Arc::clone(
        &backend
            .session
            .as_ref()
            .unwrap()
            .app
            .world
            .resource::<acacia_audio::AudioClock>()
            .0,
    );
    let started = clock.current_samples();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while clock.current_samples() == started && std::time::Instant::now() < deadline {
        backend.step(1).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let advanced = clock.current_samples();
    let presented = ring.newest_sequence();
    backend.exit().unwrap();
    assert!(
        presented > 0,
        "the session must present the frames it ticks"
    );
    assert!(
        advanced > started,
        "a presenting Play must drive the project's audio output: DSP time stayed at {started} samples"
    );
}

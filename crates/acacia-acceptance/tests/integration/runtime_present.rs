use std::path::Path;

use acacia_app::App;
use acacia_editor_play::{PlayError, PlayModeBackend, PlayViewport};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_editor_runtime::test_support::{
    enter_with, present_target, two_root_world, write_test_manifest,
};
use acacia_gpu::test_helpers::{GpuRequirement, gpu_requirement, gpu_test_adapter_policy};
use acacia_paths::AcaciaPaths;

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

/// Enter Play, or report that this machine has no GPU to present with when
/// the run lets a GPU test pass without one.
fn enter_presenting(
    backend: &mut RuntimePlayBackend,
    project: &Path,
    install: impl FnOnce(&mut App) -> Result<(), PlayError>,
) -> bool {
    match enter_with(backend, &two_root_world(), project, install) {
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
        let world = backend.play_session_mut().unwrap().world_mut();
        let seen = std::mem::take(&mut world.resource_mut::<SeenWindows>().0);
        assert_eq!(seen.len(), 1, "one step ticks one frame: {seen:?}");
        seen[0]
    }

    fn screen_size(backend: &RuntimePlayBackend) -> acacia_render::ScreenSize {
        *backend
            .play_session()
            .unwrap()
            .world()
            .resource::<acacia_render::ScreenSize>()
    }

    #[test]
    fn presenting_play_reports_the_present_targets_screen_to_the_game() {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let project = presenting_project(temp.path(), &["acacia-rendering", "acacia-window"]);
        let (_ring, present) = present_target(temp.path(), 1, 64, 48, 2.0);
        let mut backend = RuntimePlayBackend::new(&[])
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
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let project = presenting_project(temp.path(), &["acacia-rendering", "acacia-window"]);
        let (_ring, present) = present_target(temp.path(), 1, 64, 48, 1.0);
        let mut backend = RuntimePlayBackend::new(&[])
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
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let project = presenting_project(temp.path(), &["acacia-rendering", "acacia-window"]);
        let (_ring, present) = present_target(temp.path(), 1, 64, 48, 1.0);
        let mut backend = RuntimePlayBackend::new(&[])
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
                .play_session()
                .unwrap()
                .world()
                .resource::<SeenWindows>()
                .0
                .is_empty()
        );
        backend.exit().unwrap();
    }

    #[test]
    fn a_new_present_target_shows_the_current_frame_without_ticking_the_game() {
        crate::initialize_editor_registry();
        let temp = tempfile::tempdir().unwrap();
        let project = presenting_project(temp.path(), &["acacia-rendering", "acacia-window"]);
        let (_ring, present) = present_target(temp.path(), 1, 64, 48, 1.0);
        let mut backend = RuntimePlayBackend::new(&[])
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
            let world = backend.play_session().unwrap().world();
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

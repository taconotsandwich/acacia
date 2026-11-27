//! Play helpers for the tests, in this crate and outside it, that enter Play.

use std::path::Path;

use acacia_app::App;
use acacia_node::{NodeFile, create_node, save_world_node};
use uuid::Uuid;

use super::RuntimePlayBackend;

/// A world of two empty 3D root nodes, serialized as the editor saves it.
pub fn two_root_world() -> NodeFile {
    let mut app = super::app_stack::build_physics_app();
    let root_a = create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.assign_id(root_a);
    let root_b = create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.assign_id(root_b);
    save_world_node(
        &app.world,
        Uuid::new_v4(),
        "TwoRootWorld",
        &[root_a, root_b],
    )
    .expect("world should serialize")
}

/// Write the manifest of a project that enables `packages`, followed by
/// `extra`.
pub fn write_test_manifest(project: &Path, packages: &[&str], extra: &str) {
    let packages = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project.join("acacia.toml"),
        format!("[engine.packages]\nenabled = [{packages}]\n{extra}"),
    )
    .unwrap();
}

/// Enter Play with fixture systems installed before the world loads.
pub fn enter_with(
    backend: &mut RuntimePlayBackend,
    world: &NodeFile,
    project: &Path,
    install: impl FnOnce(&mut App) -> Result<(), acacia_editor_play::PlayError>,
) -> Result<acacia_editor_play::PlayStepResult, acacia_editor_play::PlayError> {
    backend.enter_with(world, project, install)
}

/// The graphics adapter a project test asks Play to use.
#[cfg(feature = "project-tests")]
pub fn play_adapter(adapter: Option<acacia_test::TestGpuAdapter>) -> super::presenter::PlayAdapter {
    super::testing::play_adapter(adapter)
}

/// An observer of a scoped Editor capture's lifetime.
#[cfg(feature = "project-tests")]
pub type CaptureObserver =
    std::rc::Weak<std::cell::RefCell<Box<dyn super::editor_capture::EditorCapture>>>;

/// Observe when the scoped Editor capture is released after a project test.
#[cfg(feature = "project-tests")]
pub fn editor_capture(backend: &RuntimePlayBackend) -> Option<CaptureObserver> {
    backend.test_editor_viewport.clone()
}

/// A ring the Game View would show, and the target that names it.
pub fn present_target(
    root: &Path,
    generation: u64,
    width: u32,
    height: u32,
    scale: f64,
) -> (
    acacia_editor_play::frame_ring::FrameRing,
    acacia_editor_play::PresentTarget,
) {
    let ring_path = root.join(format!("game-{generation}.ring"));
    let ring = acacia_editor_play::frame_ring::FrameRing::create(
        &ring_path,
        acacia_editor_play::FrameDescriptor::new(generation, width, height).unwrap(),
        acacia_editor_play::frame_ring::FrameStorage::Memory,
    )
    .unwrap();
    let target = acacia_editor_play::PresentTarget {
        ring_path,
        descriptor: ring.descriptor(),
        scale,
    };
    (ring, target)
}

/// Write `content` to the file at `relative` in the project at `project`.
pub fn write_test_setting(project: &Path, relative: &str, content: &str) {
    let path = project.join(relative);
    let parent = path.parent().expect("a setting lives in a directory");
    std::fs::create_dir_all(parent).expect("the setting's directory should be created");
    std::fs::write(path, content).expect("the setting should be written");
}

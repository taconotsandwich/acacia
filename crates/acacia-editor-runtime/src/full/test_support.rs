//! Fixtures for the tests of this crate and of the package editor crates
//! that take part in its play sessions: a world to enter and the project
//! files a session reads as it enters.

use std::path::Path;

use acacia_node::{NodeDimension, NodeFile, create_node, save_world_node};
use uuid::Uuid;

use super::RuntimePlayBackend;

/// A world of two empty 3D roots, saved the way the editor saves one.
pub fn two_root_world() -> NodeFile {
    let mut app = RuntimePlayBackend::build_app();
    let root_a = create_node(&mut app.world, NodeDimension::D3);
    app.world.assign_id(root_a);
    let root_b = create_node(&mut app.world, NodeDimension::D3);
    app.world.assign_id(root_b);
    save_world_node(
        &app.world,
        Uuid::new_v4(),
        "TwoRootWorld",
        &[root_a, root_b],
    )
    .expect("world should serialize")
}

/// Write the manifest of the project at `project`, enabling `packages`, with
/// `extra` after the package list.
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
    .expect("the project manifest should be written");
}

/// Write `content` to the file at `relative` in the project at `project`.
pub fn write_test_setting(project: &Path, relative: &str, content: &str) {
    let path = project.join(relative);
    let parent = path.parent().expect("a setting lives in a directory");
    std::fs::create_dir_all(parent).expect("the setting's directory should be created");
    std::fs::write(path, content).expect("the setting should be written");
}

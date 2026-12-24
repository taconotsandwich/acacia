//! A project on disk whose games an editor session plays in real children, each
//! in the image of its role: for the tests of the Play child and of the package
//! editor crates that offer Play a plan.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use acacia_asset::{ImportTarget, ProjectImportStore, RuntimeRole};
use acacia_node::NodeFile;
use acacia_project::manifest::ProjectManifest;
use acacia_project::native_plugins::{build_runtime_plugins, play_image::role_image_root};

use crate::play::PlayChild;
use crate::project::{BuildCancelHandle, BuildScriptsParams, prepare_build_scripts_params, run_build_scripts_blocking};
use crate::session::EditorSession;
use crate::state::{EditorState, Node};

pub const ROLES: [RuntimeRole; 2] = [RuntimeRole::Server, RuntimeRole::Client];

/// Record that the project at `root` has nothing to import.
pub fn write_import_manifest(root: &Path) {
    let mut write = ProjectImportStore::begin_write(root).unwrap();
    let _ = write.manifest_mut(&ImportTarget::editor());
    write.commit().unwrap();
}

/// Write the C# `scripts` of the project at `root`, each by its file name.
pub fn write_managed_scripts(root: &Path, scripts: &[(&str, &str)]) {
    let folder = root.join("assets/scripts/csharp");
    std::fs::create_dir_all(&folder).unwrap();
    for (name, source) in scripts {
        std::fs::write(folder.join(name), source).unwrap();
    }
}

/// Compile the C# scripts of the project at `root` for `role`. Returns their
/// assembly.
pub fn build_managed_scripts(root: &Path, role: RuntimeRole) -> Vec<u8> {
    let params = BuildScriptsParams {
        role,
        ..prepare_build_scripts_params(root.to_str().unwrap()).unwrap()
    };
    let built = run_build_scripts_blocking(&params, &BuildCancelHandle::new(), |_| {}).unwrap();
    std::fs::read(built.script_assembly_path.unwrap()).unwrap()
}

/// Build the image of `role` in the caller's target folder, when it has one.
/// These fixture builds run one after the other, so they can reuse the
/// caller's compiled engine without a copy of the target tree each.
pub fn share_target(root: &Path, role: RuntimeRole) {
    if let Some(target) = std::env::var_os("CARGO_TARGET_DIR") {
        let target = PathBuf::from(target).canonicalize().unwrap();
        let image = role_image_root(root, role);
        std::fs::create_dir_all(&image).unwrap();
        std::os::unix::fs::symlink(target, image.join("target")).unwrap();
    }
}

/// Build the image the games of `role` run in.
pub fn build_image(root: &Path, role: RuntimeRole) {
    let manifest = ProjectManifest::load(root).unwrap();
    build_runtime_plugins(root, &manifest, role, &|| false).unwrap();
}

/// The project at `root` open in the editor, with `world` as its `document`.
pub fn open_session(root: &Path, document: &str, world: NodeFile) -> EditorSession {
    let mut state = EditorState::default();
    state.set_project("Play", root.to_str().unwrap(), "Ready");
    state.set_world_document(document, &world.header);
    state.set_nodes(world.nodes.into_iter().map(Node::from_node_data).collect());
    let mut session = EditorSession::from_state(state);
    session.install_play_backend(PlayChild::new()).unwrap();
    session
}

/// What the game `index` of Play published.
pub fn published_values(session: &EditorSession, index: usize) -> BTreeMap<String, String> {
    session
        .play_published_values(index)
        .iter()
        .map(|published| (published.key.clone(), published.value.clone()))
        .collect()
}

pub fn is_running(process: &str) -> bool {
    Command::new("kill")
        .args(["-0", process])
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
}

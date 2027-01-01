//! What an asynchronous load does when its file changes between the call that
//! prepares it and its activation.

use acacia_app::App;
use acacia_loader::AssetLoaderPlugin;
use std::path::PathBuf;
use uuid::Uuid;

use super::load_node_async;
use crate::operation::NodeLoadOpState;
use crate::{LoadedNodeRegistry, NodeData, NodeFile, NodeHeader, NodeLoadOperation, NodePlugin};

struct Scene {
    app: App,
    path: PathBuf,
    operation: NodeLoadOperation,
}

impl Drop for Scene {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn file(name: &str) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: name.into(),
            format_version: crate::NODE_FILE_FORMAT,
            settings: Default::default(),
        },
        nodes: vec![NodeData::general(Uuid::new_v4(), name)],
    }
}

fn bytes(file: &NodeFile) -> Vec<u8> {
    crate::binary::write::write_binary(file).unwrap()
}

/// Whether `operation` keeps the file it decoded, which this puts back.
fn holds_file(operation: &NodeLoadOperation) -> bool {
    let Some(file) = operation.take_decoded_file() else {
        return false;
    };
    operation.set_decoded_file(file);
    true
}

impl Scene {
    /// An operation ready to activate `file`.
    fn ready(file: &NodeFile) -> Self {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(NodePlugin);
        let path = std::env::temp_dir().join(format!("acacia_node_change_{}.acacia", Uuid::new_v4()));
        std::fs::write(&path, bytes(file)).unwrap();
        let operation = load_node_async(&mut app.world, path.to_str().unwrap());
        app.update();
        assert_eq!(operation.state(), NodeLoadOpState::Ready);
        assert!(holds_file(&operation));
        Self { app, path, operation }
    }

    fn activate(&mut self) -> NodeLoadOpState {
        assert!(self.operation.allow_activation());
        self.app.update();
        assert!(!holds_file(&self.operation));
        self.operation.state()
    }

    fn is_loaded(&self, file: &NodeFile) -> bool {
        let loaded = self
            .app
            .world
            .resource::<LoadedNodeRegistry>()
            .is_loaded(file.header.id);
        assert_eq!(self.app.world.lookup_by_id(file.nodes[0].id).is_some(), loaded);
        loaded
    }
}

#[test]
fn an_unchanged_file_activates_as_prepared() {
    let scene_file = file("Kept");
    let mut scene = Scene::ready(&scene_file);
    assert_eq!(scene.activate(), NodeLoadOpState::Complete);
    assert!(scene.is_loaded(&scene_file));
}

/// The names have one length, so the two files have one size.
#[test]
fn a_replaced_file_activates_with_its_new_content() {
    let (old, new) = (file("Old"), file("New"));
    assert_eq!(bytes(&old).len(), bytes(&new).len());
    let mut scene = Scene::ready(&old);
    std::fs::write(&scene.path, bytes(&new)).unwrap();
    assert_eq!(scene.activate(), NodeLoadOpState::Complete);
    assert!(scene.is_loaded(&new));
    assert!(!scene.is_loaded(&old));
    assert_eq!(scene.operation.node_id(), Some(new.header.id));
}

#[test]
fn a_file_damaged_or_removed_after_preparing_fails_the_activation() {
    let scene_file = file("Lost");
    let mut damaged = Scene::ready(&scene_file);
    let mut content = bytes(&scene_file);
    content.pop();
    std::fs::write(&damaged.path, content).unwrap();
    assert_eq!(damaged.activate(), NodeLoadOpState::Failed);
    assert!(!damaged.is_loaded(&scene_file));

    let mut removed = Scene::ready(&scene_file);
    std::fs::remove_file(&removed.path).unwrap();
    assert_eq!(removed.activate(), NodeLoadOpState::Failed);
    assert!(!removed.is_loaded(&scene_file));
}

#[test]
fn a_cancelled_load_spawns_nothing_and_drops_its_file() {
    let scene_file = file("Cancelled");
    let mut scene = Scene::ready(&scene_file);
    assert!(scene.operation.allow_activation());
    assert!(scene.operation.cancel());
    assert!(!holds_file(&scene.operation));
    scene.app.update();
    assert_eq!(scene.operation.state(), NodeLoadOpState::Cancelled);
    assert!(!scene.is_loaded(&scene_file));
}

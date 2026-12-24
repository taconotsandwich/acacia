use std::sync::{Arc, mpsc};
use std::thread;

use super::{EditorPanelSnapshot, EditorState};
use crate::state::{AssetEntry, PublishedSnapshot, SnapshotHandle};

fn named_snapshot(status: &str) -> EditorPanelSnapshot {
    let mut snapshot = EditorState::default().snapshot();
    snapshot.viewport_status = status.to_string();
    snapshot
}

#[test]
fn snapshot_handle_is_send_and_sync() {
    fn assert_shareable<T: Send + Sync + Clone>() {}
    assert_shareable::<SnapshotHandle>();
}

#[test]
fn publishing_a_snapshot_bumps_the_version() {
    let handle = SnapshotHandle::new(named_snapshot("first"));
    let first = handle.read();
    assert_eq!(first.version, 1, "the seeded snapshot is version 1");
    assert_eq!(first.snapshot.viewport_status, "first");

    let published = handle.publish(named_snapshot("second"));
    let second = handle.read();
    assert_eq!(second.version, 2, "a publish raises the version by one");
    assert_eq!(second.snapshot.viewport_status, "second");
    assert!(
        Arc::ptr_eq(&published, &second.snapshot),
        "readers must see the very allocation that was published"
    );
    assert_eq!(handle.version(), 2, "version() agrees with read()");
}

#[test]
fn another_thread_reads_the_published_snapshot_without_cloning_it() {
    let handle = SnapshotHandle::new(named_snapshot("seed"));
    let reader = handle.clone();
    let (publish_done, wait_for_publish) = mpsc::channel::<()>();

    let observer = thread::spawn(move || -> PublishedSnapshot {
        wait_for_publish
            .recv()
            .expect("the publishing thread must signal before dropping the sender");
        reader.read()
    });

    let published = handle.publish(named_snapshot("published"));
    publish_done.send(()).expect("the reader thread is alive");
    let observed = observer.join().expect("reader thread must not panic");

    assert_eq!(observed.version, 2, "the reader observes the new version");
    assert!(
        Arc::ptr_eq(&published, &observed.snapshot),
        "the reader shares the published allocation instead of a deep clone"
    );
    assert_eq!(observed.snapshot.viewport_status, "published");
}

#[test]
fn republishing_equal_contents_is_still_detectable_by_version() {
    let handle = SnapshotHandle::new(named_snapshot("unchanged"));
    let before = handle.read();

    let published = handle.publish(named_snapshot("unchanged"));

    let after = handle.read();
    assert_eq!(
        *after.snapshot, *before.snapshot,
        "the republished snapshot carries identical contents"
    );
    assert_eq!(
        after.version,
        before.version + 1,
        "an unchanged publish is only detectable through the version"
    );
    assert!(
        !Arc::ptr_eq(&before.snapshot, &after.snapshot),
        "each publish installs a new allocation"
    );
    assert!(Arc::ptr_eq(&published, &after.snapshot));
}

#[test]
fn a_snapshot_keeps_its_nodes_and_assets_when_the_state_changes() {
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    state.create_node();
    state.set_assets(vec![AssetEntry::new("crate", "crate", "Texture", "assets/crate.png")]);
    let held = state.snapshot();
    let (nodes, assets) = (held.nodes.to_vec(), held.assets.to_vec());

    state.rename_node(&held.selected_node_id, "Renamed").unwrap();
    state.set_assets(Vec::new());

    assert_eq!(held.nodes.to_vec(), nodes, "a reader's nodes stay as published");
    assert_eq!(held.assets.to_vec(), assets, "a reader's assets stay as published");
    let current = state.snapshot();
    assert_eq!(current.selected_node_name, "Renamed");
    assert!(current.assets.is_empty());
    assert!(current != held, "the two snapshots say different things");
}

#[test]
fn snapshots_share_the_nodes_and_assets_the_state_did_not_touch() {
    let mut state = EditorState::default();
    state.new_world("assets/worlds/main.acacia");
    state.create_node();
    state.set_assets(vec![AssetEntry::new("crate", "crate", "Texture", "assets/crate.png")]);
    let first = state.snapshot();

    state.rename_node(&first.selected_node_id, "Renamed").unwrap();

    let second = state.snapshot();
    assert!(std::ptr::eq(&*first.assets, &*second.assets), "a rename reads no asset");
    assert!(!std::ptr::eq(&*first.nodes, &*second.nodes));
    let third = state.snapshot();
    assert!(std::ptr::eq(&*second.nodes, &*third.nodes), "a build copies no node");
}

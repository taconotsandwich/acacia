//! The store the player installs is the one the C ABI reaches from a thread
//! with no world bound, from install until the app shuts down.

use std::collections::BTreeMap;
use std::thread;

use acacia_app::App;
use acacia_ffi_abi::out_value;
use acacia_persistence_ffi::{acacia_save_async_dispose, acacia_save_delete_slot_async, acacia_save_exists};
use acacia_runtime::PlayerPersistence;
use acacia_scripting_core::StatusCode;
use acacia_storage::SaveSystem;

/// Ask, from a new thread, whether `slot_index` holds a save.
fn exists_on_a_thread_with_no_world(slot_index: u32) -> (StatusCode, u8) {
    thread::spawn(move || out_value(|out| acacia_save_exists(slot_index, out)))
        .join()
        .expect("the thread finishes")
}

#[test]
fn threads_with_no_world_reach_the_installed_store_until_shutdown() {
    let dir = tempfile::tempdir().expect("temporary store directory");
    let player = PlayerPersistence::new(
        String::from("threads"),
        4,
        String::from("none"),
        String::from("none"),
        None,
    );
    let mut app = App::new();
    player.configure(&mut app, Some(dir.path())).expect("installs");
    let saves = (*app.world.resource::<SaveSystem>()).clone();
    saves.write_raw(0, b"tree".to_vec(), BTreeMap::new()).expect("writes");

    assert_eq!(exists_on_a_thread_with_no_world(0), (StatusCode::Ok, 1));
    let delete = thread::spawn(|| acacia_save_delete_slot_async(0))
        .join()
        .expect("the thread finishes");
    assert_ne!(delete, 0);

    app.shutdown().expect("shuts down");

    assert!(!dir.path().join("saves/slot_0.bin").exists());
    assert_eq!(
        exists_on_a_thread_with_no_world(0).0,
        StatusCode::MissingRequiredComponent
    );
    assert_eq!(acacia_save_async_dispose(delete), StatusCode::Ok);
}

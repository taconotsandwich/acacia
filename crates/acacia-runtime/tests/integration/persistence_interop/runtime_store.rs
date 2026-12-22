//! The store the player installs is the one the C ABI reaches from a thread
//! with no world bound, from install until the app shuts down.

use std::thread;

use acacia_app::App;
use acacia_persistence_ffi::{acacia_save_async_dispose, acacia_save_async_is_complete, acacia_save_list_slots_async};
use acacia_runtime::PlayerPersistence;
use acacia_scripting_core::StatusCode;

/// Start listing the slots from a new thread. 0 means the thread reached no
/// store.
fn list_on_a_thread_with_no_world() -> u64 {
    thread::spawn(|| acacia_save_list_slots_async())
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

    let list = list_on_a_thread_with_no_world();
    assert_ne!(list, 0);

    app.shutdown().expect("shuts down");

    assert_eq!(acacia_save_async_is_complete(list), 1);
    assert_eq!(list_on_a_thread_with_no_world(), 0);
    assert_eq!(acacia_save_async_dispose(list), StatusCode::Ok);
}

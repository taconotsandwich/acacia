//! The store the runtime sets: what a thread with no world bound reaches, and
//! what it does not.

use std::sync::{MutexGuard, PoisonError};
use std::thread;

use acacia_binary::Value;
use acacia_ecs::World;
use acacia_ffi_abi::{Out, out_value};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_storage::SaveSystem;

use super::{
    PROCESS_STATE, delete_slot, delete_slot_async, exists, exists_async, flush_store, read_async, take_result, tree,
};
use crate::{
    acacia_options_load, acacia_options_poll_changes, acacia_options_save, acacia_save_async_is_complete,
    acacia_save_list_slots, acacia_save_list_slots_async, acacia_save_read, acacia_save_write, acacia_save_write_async,
    reset_administrative_state, set_store,
};

/// The process-wide state, held for one test, with `store` set as the
/// runtime's. Dropping it clears the store before it lets the next test in.
struct SetStore {
    _serial: MutexGuard<'static, ()>,
}

impl Drop for SetStore {
    fn drop(&mut self) {
        set_store(None);
    }
}

fn setting_store(store: Option<SaveSystem>) -> SetStore {
    let serial = PROCESS_STATE.lock().unwrap_or_else(PoisonError::into_inner);
    set_store(store);
    SetStore { _serial: serial }
}

/// Run `body` on a new thread, which has no world bound.
fn on_a_thread_with_no_world<T: Send + 'static>(body: impl FnOnce() -> T + Send + 'static) -> T {
    thread::spawn(body).join().expect("the thread finishes")
}

fn write_slot(slot: &str, data: &[u8]) -> StatusCode {
    // SAFETY: `slot` and `data` are live buffers of their lengths, and the
    // metadata count and thumbnail are zero.
    unsafe {
        acacia_save_write(
            slot.as_ptr(),
            slot.len() as u32,
            data.as_ptr(),
            data.len() as u32,
            1,
            std::ptr::null(),
            std::ptr::null(),
            0,
            0,
            0,
            std::ptr::null(),
            0,
        )
    }
}

fn write_slot_async(slot: &str, data: &[u8]) -> u64 {
    // SAFETY: `slot` and `data` are live buffers of their lengths, and the
    // metadata count and thumbnail are zero.
    unsafe {
        acacia_save_write_async(
            slot.as_ptr(),
            slot.len() as u32,
            data.as_ptr(),
            data.len() as u32,
            1,
            std::ptr::null(),
            std::ptr::null(),
            0,
            0,
            0,
            std::ptr::null(),
            0,
        )
    }
}

/// The bytes in `slot` and their data version, read through the export.
fn read_slot(slot: &str) -> (StatusCode, Vec<u8>, i32) {
    let mut required = 0_u32;
    let mut data_version = 0_i32;
    // SAFETY: `slot` is a live buffer of its length and `out_buf` is null, so
    // only the size is reported.
    let status = unsafe {
        acacia_save_read(
            slot.as_ptr(),
            slot.len() as u32,
            std::ptr::null_mut(),
            0,
            Out::from(&mut required),
            Out::from(&mut data_version),
        )
    };
    if status != StatusCode::Ok {
        return (status, Vec::new(), 0);
    }
    let mut bytes = vec![0_u8; required as usize];
    // SAFETY: `slot` and `bytes` are live buffers of their lengths.
    let status = unsafe {
        acacia_save_read(
            slot.as_ptr(),
            slot.len() as u32,
            bytes.as_mut_ptr(),
            bytes.len() as u32,
            Out::from(&mut required),
            Out::from(&mut data_version),
        )
    };
    (status, bytes, data_version)
}

fn save_options(type_id: u64, data: &[u8]) -> u64 {
    // SAFETY: `data` is a live buffer of `data.len()` bytes.
    unsafe { acacia_options_save(type_id, data.as_ptr(), data.len() as u32) }
}

/// The options of `type_id`, read through the export.
fn load_options(type_id: u64) -> (StatusCode, Vec<u8>) {
    let mut required = 0_u32;
    // SAFETY: `out_buf` is null, so only the size is reported.
    let status = unsafe { acacia_options_load(type_id, std::ptr::null_mut(), 0, Out::from(&mut required)) };
    if status != StatusCode::Ok {
        return (status, Vec::new());
    }
    let mut bytes = vec![0_u8; required as usize];
    // SAFETY: `bytes` is a live buffer of `bytes.len()` writable bytes.
    let status = unsafe {
        acacia_options_load(
            type_id,
            bytes.as_mut_ptr(),
            bytes.len() as u32,
            Out::from(&mut required),
        )
    };
    (status, bytes)
}

#[test]
fn blocking_saves_and_options_reach_the_set_store_from_a_thread_with_no_world() {
    let dir = tempfile::tempdir().unwrap();
    let store = SaveSystem::filesystem(dir.path(), 3);
    let _set = setting_store(Some(store.clone()));
    let save = tree("score", Value::Integer(5));
    let options = tree("volume", Value::Float(0.5));

    let (sent_save, sent_options) = (save.clone(), options.clone());
    on_a_thread_with_no_world(move || {
        assert_eq!(write_slot("slot_1", &sent_save), StatusCode::Ok);
        assert_eq!(out_value(|out| exists("slot_1", out)), (StatusCode::Ok, 1));
        assert_eq!(read_slot("slot_1"), (StatusCode::Ok, sent_save, 1));
        let mut listed = 0_u32;
        // SAFETY: `out_buf` is null, so only the size is reported.
        let status = unsafe { acacia_save_list_slots(std::ptr::null_mut(), 0, Out::from(&mut listed)) };
        assert_eq!(status, StatusCode::Ok);
        assert!(listed > 2, "the list holds the slot");

        let write = save_options(9, &sent_options);
        assert_ne!(write, 0);
        assert_eq!(load_options(9), (StatusCode::Ok, sent_options));
        let mut changed = 0_u32;
        // SAFETY: `out_type_ids` is null with capacity 0 to query the count.
        let status = unsafe { acacia_options_poll_changes(std::ptr::null_mut(), 0, Out::from(&mut changed)) };
        assert_eq!((status, changed), (StatusCode::Ok, 0));
        flush_store();
        assert_eq!(take_result(write), (StatusCode::Ok, Vec::new(), 0));
    });

    assert_eq!(
        store.read_raw("slot_1").unwrap().map(|document| document.data),
        Some(save)
    );
    assert_eq!(store.options().load_raw(9).unwrap(), Some(options));
    on_a_thread_with_no_world(|| {
        assert_eq!(delete_slot("slot_1"), StatusCode::Ok);
    });
    assert_eq!(store.exists("slot_1"), Ok(false));
}

#[test]
fn async_saves_started_on_a_thread_with_no_world_finish_through_their_handles() {
    let dir = tempfile::tempdir().unwrap();
    let store = SaveSystem::filesystem(dir.path(), 3);
    let _set = setting_store(Some(store.clone()));
    let save = tree("score", Value::Integer(8));

    let sent = save.clone();
    let [write, read, exists, list, delete, gone] = on_a_thread_with_no_world(move || {
        [
            write_slot_async("slot_2", &sent),
            read_async("slot_2"),
            exists_async("slot_2"),
            acacia_save_list_slots_async(),
            delete_slot_async("slot_2"),
            exists_async("slot_2"),
        ]
    });
    for handle in [write, read, exists, list, delete, gone] {
        assert_ne!(handle, 0);
    }

    store.flush(std::time::Duration::from_secs(20)).unwrap();
    assert_eq!(acacia_save_async_is_complete(write), 1);
    assert_eq!(take_result(write), (StatusCode::Ok, Vec::new(), 0));
    assert_eq!(take_result(read), (StatusCode::Ok, save, 0));
    assert_eq!(take_result(exists), (StatusCode::Ok, Vec::new(), 1));
    let (status, listed, _) = take_result(list);
    assert_eq!(status, StatusCode::Ok);
    let mut slot_2 = Vec::new();
    slot_2.extend_from_slice(&1_u32.to_le_bytes());
    slot_2.extend_from_slice(&6_u32.to_le_bytes());
    slot_2.extend_from_slice(b"slot_2");
    slot_2.extend_from_slice(&1_i32.to_le_bytes());
    assert!(
        listed.starts_with(&slot_2),
        "one slot named slot_2 at version 1: {listed:?}"
    );
    assert_eq!(take_result(delete), (StatusCode::Ok, Vec::new(), 0));
    assert_eq!(take_result(gone), (StatusCode::Ok, Vec::new(), 0));
}

#[test]
fn a_bound_world_reaches_its_own_store_and_never_the_set_one() {
    let set_dir = tempfile::tempdir().unwrap();
    let set = SaveSystem::filesystem(set_dir.path(), 3);
    let _set = setting_store(Some(set.clone()));
    let world_dir = tempfile::tempdir().unwrap();
    let own = SaveSystem::filesystem(world_dir.path(), 3);
    let save = tree("score", Value::Integer(3));

    let mut world = World::new();
    world.insert_resource(own.options());
    world.insert_resource(own.clone());
    let write = enter_world(&mut world, |_| {
        assert_eq!(write_slot("slot_0", &save), StatusCode::Ok);
        save_options(4, &save)
    })
    .expect("no world is bound");
    assert_ne!(write, 0);
    own.flush(std::time::Duration::from_secs(20)).unwrap();
    assert_eq!(take_result(write), (StatusCode::Ok, Vec::new(), 0));
    assert_eq!(own.exists("slot_0"), Ok(true));
    assert_eq!(own.options().load_raw(4).unwrap(), Some(save.clone()));
    assert_eq!(set.exists("slot_0"), Ok(false));
    assert_eq!(set.options().load_raw(4).unwrap(), None);

    let mut bare = World::new();
    enter_world(&mut bare, |_| {
        assert_eq!(write_slot("slot_0", &save), StatusCode::MissingRequiredComponent);
        assert!(peek_last_error().starts_with("SaveSystem not configured for this runtime"));
        assert_eq!(load_options(4).0, StatusCode::MissingRequiredComponent);
        assert!(peek_last_error().starts_with("Options not configured for this runtime"));
    })
    .expect("no world is bound");
}

#[test]
fn an_administrative_reset_keeps_the_set_store() {
    let dir = tempfile::tempdir().unwrap();
    let _set = setting_store(Some(SaveSystem::filesystem(dir.path(), 3)));

    reset_administrative_state().unwrap();

    on_a_thread_with_no_world(|| {
        assert_eq!(out_value(|out| exists("slot_0", out)), (StatusCode::Ok, 0));
    });
}

const NO_SAVE_SYSTEM: &str =
    "SaveSystem unavailable: no world is bound on this thread and the runtime set no persistence store";
const NO_OPTIONS: &str =
    "Options unavailable: no world is bound on this thread and the runtime set no persistence store";

#[test]
fn clearing_the_set_store_cuts_off_every_thread_with_no_world() {
    let dir = tempfile::tempdir().unwrap();
    let _set = setting_store(Some(SaveSystem::filesystem(dir.path(), 3)));
    assert_eq!(out_value(|out| exists("slot_0", out)), (StatusCode::Ok, 0));

    set_store(None);

    let save = tree("score", Value::Integer(1));
    let missing = StatusCode::MissingRequiredComponent;
    assert_eq!(write_slot("slot_0", &save), missing);
    assert_eq!(peek_last_error(), NO_SAVE_SYSTEM);
    assert_eq!(read_slot("slot_0").0, missing);
    assert_eq!(out_value(|out| exists("slot_0", out)).0, missing);
    assert_eq!(delete_slot("slot_0"), missing);
    let mut listed = 0_u32;
    // SAFETY: `out_buf` is null, so only the size is reported.
    let status = unsafe { acacia_save_list_slots(std::ptr::null_mut(), 0, Out::from(&mut listed)) };
    assert_eq!(status, missing);

    for handle in [
        write_slot_async("slot_0", &save),
        read_async("slot_0"),
        exists_async("slot_0"),
        acacia_save_list_slots_async(),
        delete_slot_async("slot_0"),
    ] {
        assert_eq!(handle, 0);
        assert_eq!(peek_last_error(), NO_SAVE_SYSTEM);
    }

    assert_eq!(save_options(4, &save), 0);
    assert_eq!(peek_last_error(), NO_OPTIONS);
    assert_eq!(load_options(4).0, missing);
    let mut changed = 0_u32;
    // SAFETY: `out_type_ids` is null with capacity 0 to query the count.
    let status = unsafe { acacia_options_poll_changes(std::ptr::null_mut(), 0, Out::from(&mut changed)) };
    assert_eq!(status, missing);
    assert_eq!(peek_last_error(), NO_OPTIONS);
}

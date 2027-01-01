use super::*;
use acacia_binary::Value;
use acacia_binary::binary_value::encode_table;
use acacia_ecs::World;
use acacia_ffi_abi::{Out, out_value};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_storage::SaveSystem;
use std::ffi::CString;

mod runtime_store;
mod writes;

/// Every test that starts async operations or reaches the store the runtime
/// set shares process-wide state: the operation table, which
/// `reset_administrative_state` empties, and that store. They run one at a
/// time.
static PROCESS_STATE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn with_save_system<T>(save_system: SaveSystem, f: impl FnOnce() -> T) -> T {
    let _serial = PROCESS_STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut world = World::new();
    let options = save_system.options();
    world.insert_resource(save_system);
    world.insert_resource(options);
    enter_world(&mut world, |_| f()).expect("no world is bound")
}

fn with_temp_save_system<T>(f: impl FnOnce() -> T) -> T {
    let dir = tempfile::tempdir().unwrap();
    with_save_system(SaveSystem::filesystem(dir.path(), 3), f)
}

// The value tree bytes of a table with one key, as C# writes a save or options payload.
fn tree(key: &str, value: Value) -> Vec<u8> {
    encode_table(&[(key.to_owned(), value)].into_iter().collect()).unwrap()
}

/// Ask whether `slot` holds a save, passing the name as C# does.
fn exists(slot: &str, out: Out<'_, u8>) -> StatusCode {
    // SAFETY: `slot` is a live buffer of its length.
    unsafe { acacia_save_exists(slot.as_ptr(), slot.len() as u32, out) }
}

/// Delete `slot`, passing the name as C# does.
fn delete_slot(slot: &str) -> StatusCode {
    // SAFETY: `slot` is a live buffer of its length.
    unsafe { acacia_save_delete_slot(slot.as_ptr(), slot.len() as u32) }
}

/// Start reading `slot`, passing the name as C# does.
fn read_async(slot: &str) -> u64 {
    // SAFETY: `slot` is a live buffer of its length.
    unsafe { acacia_save_read_async(slot.as_ptr(), slot.len() as u32) }
}

/// Start deleting `slot`, passing the name as C# does.
fn delete_slot_async(slot: &str) -> u64 {
    // SAFETY: `slot` is a live buffer of its length.
    unsafe { acacia_save_delete_slot_async(slot.as_ptr(), slot.len() as u32) }
}

/// Start asking whether `slot` holds a save, passing the name as C# does.
fn exists_async(slot: &str) -> u64 {
    // SAFETY: `slot` is a live buffer of its length.
    unsafe { acacia_save_exists_async(slot.as_ptr(), slot.len() as u32) }
}

#[test]
fn save_exists_reports_written_slot() {
    with_temp_save_system(|| {
        let encoded = tree("score", Value::Integer(5));

        // SAFETY: `encoded` is a live buffer of `encoded.len()` bytes and the
        // metadata count is zero.
        let status = unsafe {
            acacia_save_write(
                b"slot_0".as_ptr(),
                6,
                encoded.as_ptr(),
                encoded.len() as u32,
                0,
                std::ptr::null(),
                std::ptr::null(),
                0,
                0,
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let (status, exists) = out_value(|out| exists("slot_0", out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(exists, 1);
    });
}

#[test]
fn save_outputs_name_a_null_argument() {
    with_temp_save_system(|| {
        assert_eq!(exists("slot_0", Out::null()), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_exists: null pointer");

        let mut written = 0_u32;
        // SAFETY: `out_buf` is null, so only the size is reported.
        let status = unsafe {
            acacia_save_read(
                b"slot_0".as_ptr(),
                6,
                std::ptr::null_mut(),
                0,
                Out::from(&mut written),
                Out::null(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_data_version: null pointer");

        // SAFETY: `out_buf` is null, so only the size is reported.
        let status = unsafe { acacia_save_list_slots(std::ptr::null_mut(), 0, Out::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_written: null pointer");

        let mut data_version = 0_i32;
        let mut bool_value = 0_u8;
        // SAFETY: `out_buf` is null, so only the size is reported.
        let status = unsafe {
            acacia_save_async_take(
                0,
                std::ptr::null_mut(),
                0,
                Out::null(),
                Out::from(&mut data_version),
                Out::from(&mut bool_value),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_written: null pointer");
    });
}

#[test]
fn save_buffers_name_a_bad_argument() {
    with_temp_save_system(|| {
        // SAFETY: a null `data` with a non-zero length is rejected unread.
        let handle = unsafe { acacia_options_save(44, std::ptr::null(), 3) };
        assert_eq!(handle, 0);
        assert_eq!(peek_last_error(), "data: null pointer with length 3");

        let encoded = tree("score", Value::Integer(0));
        let values = [std::ptr::null::<u8>()];
        // SAFETY: a null `metadata_keys` with a non-zero count is rejected
        // unread; `encoded` and `values` are live buffers of their lengths.
        let status = unsafe {
            acacia_save_write(
                b"slot_0".as_ptr(),
                6,
                encoded.as_ptr(),
                encoded.len() as u32,
                0,
                std::ptr::null(),
                values.as_ptr(),
                1,
                0,
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "metadata_keys: null pointer with length 1");

        let words = [0u64; 2];
        let misaligned_keys = words.as_ptr().cast::<u8>().wrapping_add(1).cast::<*const u8>();
        // SAFETY: a misaligned `metadata_keys` is rejected unread.
        let status = unsafe {
            acacia_save_write(
                b"slot_0".as_ptr(),
                6,
                encoded.as_ptr(),
                encoded.len() as u32,
                0,
                misaligned_keys,
                values.as_ptr(),
                1,
                0,
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "metadata_keys: misaligned pointer for alignment 8");

        // SAFETY: a null `data` with a non-zero length is rejected unread.
        let handle = unsafe {
            acacia_save_write_async(
                b"slot_0".as_ptr(),
                6,
                std::ptr::null(),
                2,
                0,
                std::ptr::null(),
                std::ptr::null(),
                0,
                0,
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(handle, 0);
        assert_eq!(peek_last_error(), "data: null pointer with length 2");
    });
}

#[test]
fn save_metadata_names_a_bad_key_or_value() {
    with_temp_save_system(|| {
        let encoded = tree("score", Value::Integer(0));
        let key = c"level".as_ptr().cast::<u8>();
        let bad_value = c"ab\xffc".as_ptr().cast::<u8>();
        let cases = [
            (std::ptr::null(), key, "key: null pointer"),
            (key, bad_value, "value: invalid UTF-8 at byte 2"),
        ];
        for (key, value, error) in cases {
            let (keys, values) = ([key], [value]);
            // SAFETY: `encoded` is a live buffer of its length, `keys` and
            // `values` hold one pointer each, and each non-null pointer is a
            // NUL-terminated static string.
            let status = unsafe {
                acacia_save_write(
                    b"slot_0".as_ptr(),
                    6,
                    encoded.as_ptr(),
                    encoded.len() as u32,
                    0,
                    keys.as_ptr(),
                    values.as_ptr(),
                    1,
                    0,
                    0,
                    std::ptr::null(),
                    0,
                )
            };
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), error);

            // SAFETY: as for `acacia_save_write` above.
            let handle = unsafe {
                acacia_save_write_async(
                    b"slot_0".as_ptr(),
                    6,
                    encoded.as_ptr(),
                    encoded.len() as u32,
                    0,
                    keys.as_ptr(),
                    values.as_ptr(),
                    1,
                    0,
                    0,
                    std::ptr::null(),
                    0,
                )
            };
            assert_eq!(handle, 0);
            assert_eq!(peek_last_error(), error);
        }

        let mut held = u8::MAX;
        assert_eq!(exists("slot_0", Out::from(&mut held)), StatusCode::Ok);
        assert_eq!(held, 0);
    });
}

#[test]
fn save_ffi_requires_explicit_persistence_manager() {
    let mut world = World::new();
    enter_world(&mut world, |scope| {
        let encoded = tree("score", Value::Integer(5));

        // SAFETY: `encoded` is a live buffer of `encoded.len()` bytes and the
        // metadata count is zero.
        let status = unsafe {
            acacia_save_write(
                b"slot_0".as_ptr(),
                6,
                encoded.as_ptr(),
                encoded.len() as u32,
                0,
                std::ptr::null(),
                std::ptr::null(),
                0,
                0,
                0,
                std::ptr::null(),
                0,
            )
        };

        assert_eq!(status, StatusCode::MissingRequiredComponent);
        scope.with_mut(|world| assert!(world.get_resource::<SaveSystem>().is_none()));
    })
    .expect("no world is bound");
}

#[test]
fn options_ffi_round_trips_type_data() {
    with_temp_save_system(|| {
        let mut required = 0_u32;
        // SAFETY: `out_buf` is null, so only the size is reported.
        let status = unsafe { acacia_options_load(44, std::ptr::null_mut(), 0, Out::from(&mut required)) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        let encoded = tree("master_volume", Value::Float(0.75));

        // SAFETY: `encoded` is a live buffer of `encoded.len()` bytes.
        let write = unsafe { acacia_options_save(44, encoded.as_ptr(), encoded.len() as u32) };
        assert_ne!(write, 0);

        // SAFETY: `out_buf` is null, so only the size is reported.
        let status = unsafe { acacia_options_load(44, std::ptr::null_mut(), 0, Out::from(&mut required)) };
        assert_eq!(status, StatusCode::Ok);
        assert!(required > 0);

        let mut out = vec![0u8; required as usize];
        let mut written = 0_u32;
        // SAFETY: `out` is a live buffer of `out.len()` writable bytes.
        let status = unsafe { acacia_options_load(44, out.as_mut_ptr(), out.len() as u32, Out::from(&mut written)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, encoded);

        let mut polled = 0_u32;
        // SAFETY: `out_type_ids` is null with capacity 0 to query the pending count.
        let status = unsafe { acacia_options_poll_changes(std::ptr::null_mut(), 0, Out::from(&mut polled)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(polled, 1);

        flush_store();
        assert_eq!(take_result(write), (StatusCode::Ok, Vec::new(), 0));
    });
}

#[test]
fn options_save_hands_back_the_write_that_reaches_the_store() {
    let dir = tempfile::tempdir().unwrap();
    let encoded = tree("master_volume", Value::Float(0.75));
    with_save_system(SaveSystem::filesystem(dir.path(), 3), || {
        // SAFETY: `encoded` is a live buffer of `encoded.len()` bytes.
        let write = unsafe { acacia_options_save(44, encoded.as_ptr(), encoded.len() as u32) };
        assert_ne!(write, 0);
        flush_store();
        assert_eq!(acacia_save_async_is_complete(write), 1);
        assert_eq!(take_result(write), (StatusCode::Ok, Vec::new(), 0));
        assert_eq!(acacia_save_async_dispose(write), StatusCode::InvalidHandle);
    });
    let reopened = SaveSystem::filesystem(dir.path(), 3).options();
    assert_eq!(reopened.load_raw(44).unwrap(), Some(encoded));
}

#[test]
fn options_save_is_read_back_at_once_while_its_write_waits() {
    with_gated_save_system(|gate| {
        let encoded = tree("master_volume", Value::Float(0.5));
        // SAFETY: `encoded` is a live buffer of `encoded.len()` bytes.
        let write = unsafe { acacia_options_save(7, encoded.as_ptr(), encoded.len() as u32) };
        assert_ne!(write, 0);
        assert_eq!(acacia_save_async_is_complete(write), 0);

        let mut out = vec![0u8; encoded.len()];
        let mut written = 0_u32;
        // SAFETY: `out` is a live buffer of `out.len()` writable bytes.
        let status = unsafe { acacia_options_load(7, out.as_mut_ptr(), out.len() as u32, Out::from(&mut written)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, encoded);
        assert_eq!(acacia_save_async_is_complete(write), 0);

        gate.open();
        flush_store();
        assert_eq!(take_result(write), (StatusCode::Ok, Vec::new(), 0));
    });
}

#[test]
fn options_save_reports_a_save_that_does_not_start() {
    let encoded = tree("master_volume", Value::Float(0.25));
    let mut world = World::new();
    enter_world(&mut world, |_| {
        // SAFETY: `encoded` is a live buffer of `encoded.len()` bytes.
        let handle = unsafe { acacia_options_save(44, encoded.as_ptr(), encoded.len() as u32) };
        assert_eq!(handle, 0);
        assert!(peek_last_error().starts_with("Options not configured for this runtime"));
    })
    .expect("no world is bound");

    let unreadable = ReadOnlyBackend([("options.bin".to_owned(), b"junk".to_vec())].into());
    with_save_system(SaveSystem::new(unreadable, 3), || {
        // SAFETY: `encoded` is a live buffer of `encoded.len()` bytes.
        let handle = unsafe { acacia_options_save(44, encoded.as_ptr(), encoded.len() as u32) };
        assert_eq!(handle, 0);
        assert_eq!(
            peek_last_error(),
            "invalid persistence data: persistence document has invalid magic"
        );
    });
}

#[test]
fn options_write_failure_arrives_through_the_handle() {
    with_save_system(SaveSystem::new(ReadOnlyBackend::default(), 3), || {
        let encoded = tree("master_volume", Value::Float(0.25));
        // SAFETY: `encoded` is a live buffer of `encoded.len()` bytes.
        let write = unsafe { acacia_options_save(44, encoded.as_ptr(), encoded.len() as u32) };
        assert_ne!(write, 0);
        flush_store();
        assert_eq!(acacia_save_async_is_complete(write), 1);

        let (status, bytes, _) = take_result(write);
        assert_eq!((status, bytes), (StatusCode::InternalError, Vec::new()));
        assert_eq!(peek_last_error(), "I/O error: the backend is read-only");
        assert_eq!(acacia_save_async_dispose(write), StatusCode::InvalidHandle);
    });
}

#[test]
fn options_poll_changes_reports_and_drains_rust_writes() {
    let dir = tempfile::tempdir().unwrap();
    let mut world = World::new();
    let save_system = SaveSystem::filesystem(dir.path(), 3);
    let options = save_system.options();
    world.insert_resource(save_system);
    world.insert_resource(options.clone());

    options.save_raw(77, tree("volume", Value::Float(0.25))).unwrap();
    options.save_raw(88, tree("volume", Value::Float(0.5))).unwrap();
    options.save_raw(77, tree("volume", Value::Float(0.75))).unwrap();

    enter_world(&mut world, |_| {
        let mut count = 0_u32;
        let mut one = [0_u64; 1];
        // SAFETY: `one` is a live aligned buffer of 1 writable `u64`.
        let status = unsafe { acacia_options_poll_changes(one.as_mut_ptr(), 1, Out::from(&mut count)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(count, 2);

        let mut buf = [0_u64; 4];
        // SAFETY: `buf` is a live aligned buffer of 4 writable `u64`s.
        let status = unsafe { acacia_options_poll_changes(buf.as_mut_ptr(), 4, Out::from(&mut count)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(count, 2);
        assert_eq!(&buf[..2], &[77, 88]);

        // SAFETY: `buf` is a live aligned buffer of 4 writable `u64`s.
        let status = unsafe { acacia_options_poll_changes(buf.as_mut_ptr(), 4, Out::from(&mut count)) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(count, 0);
    })
    .expect("no world is bound");
}

#[test]
fn save_ffi_round_trips_reads_lists_and_deletes_slot() {
    with_temp_save_system(|| {
        let encoded = tree("score", Value::Integer(42));

        let key = CString::new("character").unwrap();
        let value = CString::new("Aria").unwrap();
        let keys = [key.as_ptr().cast::<u8>()];
        let values = [value.as_ptr().cast::<u8>()];
        let pixels = [9_u8, 8, 7, 255];

        // SAFETY: `encoded` and `pixels` are live buffers of their lengths,
        // and `keys` and `values` each hold one live NUL-terminated string.
        let status = unsafe {
            acacia_save_write(
                b"slot_1".as_ptr(),
                6,
                encoded.as_ptr(),
                encoded.len() as u32,
                3,
                keys.as_ptr(),
                values.as_ptr(),
                1,
                1,
                1,
                pixels.as_ptr(),
                4,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let mut required = 0_u32;
        let mut data_version = 0_i32;
        // SAFETY: `out_buf` is null, so only the size is reported.
        let status = unsafe {
            acacia_save_read(
                b"slot_1".as_ptr(),
                6,
                std::ptr::null_mut(),
                0,
                Out::from(&mut required),
                Out::from(&mut data_version),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(data_version, 3);
        assert!(required > 0);

        let mut out = vec![0u8; required as usize];
        let mut written = 0_u32;
        let mut data_version = 0_i32;
        // SAFETY: `out` is a live buffer of `out.len()` writable bytes.
        let status = unsafe {
            acacia_save_read(
                b"slot_1".as_ptr(),
                6,
                out.as_mut_ptr(),
                out.len() as u32,
                Out::from(&mut written),
                Out::from(&mut data_version),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, encoded);

        let mut required = 0_u32;
        // SAFETY: `out_buf` is null, so only the size is reported.
        let status = unsafe { acacia_save_list_slots(std::ptr::null_mut(), 0, Out::from(&mut required)) };
        assert_eq!(status, StatusCode::Ok);
        let mut list = vec![0u8; required as usize];
        // SAFETY: `list` is a live buffer of `list.len()` writable bytes.
        let (status, _) = out_value(|out| unsafe { acacia_save_list_slots(list.as_mut_ptr(), list.len() as u32, out) });
        assert_eq!(status, StatusCode::Ok);
        let slots = save_system().unwrap().list_slots().unwrap();
        let [slot] = &slots[..] else {
            panic!("one slot: {slots:?}");
        };
        assert_eq!(
            (
                slot.name.as_str(),
                slot.data_version,
                &slot.custom_metadata["character"]
            ),
            ("slot_1", 3, &"Aria".to_owned())
        );
        let thumbnail = slot.thumbnail.as_ref().expect("the written thumbnail");
        assert_eq!(
            (thumbnail.width(), thumbnail.height(), thumbnail.pixels()),
            (1, 1, &pixels[..])
        );
        assert_eq!(list, encode_slots(&slots));

        let status = delete_slot("slot_1");
        assert_eq!(status, StatusCode::Ok);
        let (status, exists) = out_value(|out| exists("slot_1", out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(exists, 0);
    });
}

#[test]
fn save_async_write_and_read_complete_through_handles() {
    with_temp_save_system(|| {
        let encoded = tree("score", Value::Integer(99));

        // SAFETY: `encoded` is a live buffer of `encoded.len()` bytes and the
        // metadata count is zero.
        let write_handle = unsafe {
            acacia_save_write_async(
                b"slot_2".as_ptr(),
                6,
                encoded.as_ptr(),
                encoded.len() as u32,
                2,
                std::ptr::null(),
                std::ptr::null(),
                0,
                0,
                0,
                std::ptr::null(),
                0,
            )
        };
        assert_ne!(write_handle, 0);
        let read_handle = read_async("slot_2");
        assert_ne!(read_handle, 0);
        flush_store();

        assert_eq!(acacia_save_async_is_complete(write_handle), 1);
        assert_eq!(take_async(write_handle, &mut []), (StatusCode::Ok, 0, 0));

        assert_eq!(acacia_save_async_is_complete(read_handle), 1);
        let (status, required, data_version) = take_async(read_handle, &mut []);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(data_version, 2);
        assert!(required > 0);

        let mut out = vec![0u8; required as usize];
        let (status, _, _) = take_async(read_handle, &mut out);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, encoded);
    });
}

/// Takes an async result into `out` (a null buffer when empty) and returns the
/// status with the written length and data version.
fn take_async(handle: u64, out: &mut [u8]) -> (StatusCode, u32, i32) {
    let out_buf = if out.is_empty() {
        std::ptr::null_mut()
    } else {
        out.as_mut_ptr()
    };
    let mut written = u32::MAX;
    let mut data_version = i32::MAX;
    let mut bool_value = 0_u8;
    // SAFETY: `out_buf` is null or the live `out` buffer of `out.len()` bytes.
    let status = unsafe {
        acacia_save_async_take(
            handle,
            out_buf,
            out.len() as u32,
            Out::from(&mut written),
            Out::from(&mut data_version),
            Out::from(&mut bool_value),
        )
    };
    assert_eq!(status, StatusCode::Ok);
    (status, written, data_version)
}

/// Waits until the world's store has finished every operation started so far.
/// They touch the disk, so how long that takes depends on the host; the time
/// limit only stops an operation that never finishes.
fn flush_store() {
    save_system()
        .expect("the thread reaches a store")
        .flush(std::time::Duration::from_secs(20))
        .expect("the store finishes its operations");
}

#[test]
fn save_async_start_error_arrives_through_the_handle() {
    with_temp_save_system(|| {
        let handle = read_async("Slot 99");
        assert_ne!(handle, 0);
        assert_eq!(acacia_save_async_is_complete(handle), 1);

        let mut written = 0_u32;
        let mut data_version = 0_i32;
        let mut bool_value = 0_u8;
        // SAFETY: `out_buf` is null, so only the size would be reported.
        let status = unsafe {
            acacia_save_async_take(
                handle,
                std::ptr::null_mut(),
                0,
                Out::from(&mut written),
                Out::from(&mut data_version),
                Out::from(&mut bool_value),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            "invalid save slot name 'Slot 99': a slot name is 1 to 64 characters of lowercase ASCII letters, \
             digits, '-' and '_'"
        );
        assert_eq!(acacia_save_async_dispose(handle), StatusCode::InvalidHandle);
    });
}

#[test]
fn the_last_error_names_the_variant_of_the_message_in_the_buffer() {
    map_error(PersistenceError::SlotLimitReached { max_save_slots: 2 });
    assert_eq!(acacia_persistence_last_error(), 5);
    map_error(PersistenceError::IO("disk unplugged".to_owned()));
    assert_eq!(acacia_persistence_last_error(), 2);

    set_last_error("slot: null pointer");
    assert_eq!(acacia_persistence_last_error(), u8::MAX);

    assert!(options().is_err(), "no world is bound and the runtime set no store");
    assert_eq!(acacia_persistence_last_error(), 0);
}

#[test]
fn store_worker_failures_map_to_internal_error() {
    assert_eq!(
        map_error(PersistenceError::FlushTimedOut { pending: 1 }),
        StatusCode::InternalError
    );
    assert_eq!(
        map_error(PersistenceError::WorkerPanicked("boom".to_owned())),
        StatusCode::InternalError
    );
    assert_eq!(peek_last_error(), "persistence worker panicked: boom");
}

/// The fixture exports the source declares but the table lists only with the
/// `test-fixtures` feature.
const TEST_FIXTURE_EXPORTS: [&str; 3] = [
    "acacia_test_persistence_flush",
    "acacia_test_persistence_world_install",
    "acacia_test_persistence_world_uninstall",
];

#[test]
fn every_persistence_export_is_registered() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let missing =
        acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports(&source, &crate::DOMAIN_FFI_EXPORTS)
            .unwrap();
    let expected: &[&str] = if cfg!(feature = "test-fixtures") {
        &[]
    } else {
        &TEST_FIXTURE_EXPORTS
    };
    assert_eq!(missing, expected, "unregistered persistence exports");
}

/// Every backend write waits here until the test opens it.
#[derive(Default)]
struct Gate {
    open: std::sync::Mutex<bool>,
    opened: std::sync::Condvar,
}

impl Gate {
    fn pass(&self) {
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.opened.wait(open).unwrap();
        }
    }

    fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.opened.notify_all();
    }
}

/// An in-memory backend whose writes wait at a gate.
struct GatedBackend {
    gate: std::sync::Arc<Gate>,
    data: std::sync::Mutex<std::collections::BTreeMap<String, Vec<u8>>>,
}

impl acacia_storage::PersistenceBackend for GatedBackend {
    fn read(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
        Ok(self.data.lock().unwrap().get(key).cloned())
    }

    fn write(&self, key: &str, data: &[u8]) -> Result<(), PersistenceError> {
        self.gate.pass();
        self.data.lock().unwrap().insert(key.to_owned(), data.to_vec());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), PersistenceError> {
        self.data.lock().unwrap().remove(key);
        Ok(())
    }

    fn list_keys(&self, prefix: &str) -> Result<Vec<String>, PersistenceError> {
        Ok(self
            .data
            .lock()
            .unwrap()
            .keys()
            .filter(|key| key.starts_with(prefix))
            .cloned()
            .collect())
    }
}

/// An in-memory backend that reads the keys it starts with and refuses every
/// write and delete.
#[derive(Default)]
struct ReadOnlyBackend(std::collections::BTreeMap<String, Vec<u8>>);

impl acacia_storage::PersistenceBackend for ReadOnlyBackend {
    fn read(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError> {
        Ok(self.0.get(key).cloned())
    }

    fn write(&self, _key: &str, _data: &[u8]) -> Result<(), PersistenceError> {
        Err(PersistenceError::IO("the backend is read-only".to_owned()))
    }

    fn delete(&self, _key: &str) -> Result<(), PersistenceError> {
        Err(PersistenceError::IO("the backend is read-only".to_owned()))
    }

    fn list_keys(&self, prefix: &str) -> Result<Vec<String>, PersistenceError> {
        Ok(self.0.keys().filter(|key| key.starts_with(prefix)).cloned().collect())
    }
}

fn with_gated_save_system<T>(f: impl FnOnce(&Gate) -> T) -> T {
    let gate = std::sync::Arc::new(Gate::default());
    let backend = GatedBackend {
        gate: gate.clone(),
        data: std::sync::Mutex::default(),
    };
    with_save_system(SaveSystem::new(backend, 3), || f(&gate))
}

/// Takes a finished async operation's result: its status, bytes and boolean.
fn take_result(handle: u64) -> (StatusCode, Vec<u8>, u8) {
    let mut written = 0_u32;
    let mut data_version = 0_i32;
    let mut bool_value = u8::MAX;
    // SAFETY: `out_buf` is null, so only the size is reported.
    let status = unsafe {
        acacia_save_async_take(
            handle,
            std::ptr::null_mut(),
            0,
            Out::from(&mut written),
            Out::from(&mut data_version),
            Out::from(&mut bool_value),
        )
    };
    if status != StatusCode::Ok || written == 0 {
        return (status, Vec::new(), bool_value);
    }
    let mut bytes = vec![0u8; written as usize];
    // SAFETY: `bytes` is a live buffer of `bytes.len()` writable bytes.
    let status = unsafe {
        acacia_save_async_take(
            handle,
            bytes.as_mut_ptr(),
            bytes.len() as u32,
            Out::from(&mut written),
            Out::from(&mut data_version),
            Out::from(&mut bool_value),
        )
    };
    (status, bytes, bool_value)
}

#[test]
fn save_async_operations_each_resolve_to_their_own_result_once_finished() {
    with_gated_save_system(|gate| {
        let encoded = tree("score", Value::Integer(7));
        // SAFETY: `encoded` is a live buffer of `encoded.len()` bytes and the
        // metadata count is zero.
        let write = unsafe {
            acacia_save_write_async(
                b"slot_0".as_ptr(),
                6,
                encoded.as_ptr(),
                encoded.len() as u32,
                0,
                std::ptr::null(),
                std::ptr::null(),
                0,
                0,
                0,
                std::ptr::null(),
                0,
            )
        };
        let exists_after_write = exists_async("slot_0");
        let list = acacia_save_list_slots_async();
        let delete = delete_slot_async("slot_0");
        let exists_after_delete = exists_async("slot_0");

        let handles = [write, exists_after_write, list, delete, exists_after_delete];
        for (index, handle) in handles.iter().enumerate() {
            assert_ne!(*handle, 0, "operation {index} started");
            assert_eq!(
                acacia_save_async_is_complete(*handle),
                0,
                "operation {index} is pending while the write is held"
            );
            for other in &handles[index + 1..] {
                assert_ne!(handle, other, "two operations share an id");
            }
        }

        gate.open();
        flush_store();
        for handle in handles {
            assert_eq!(acacia_save_async_is_complete(handle), 1);
        }

        assert_eq!(take_result(write), (StatusCode::Ok, Vec::new(), 0));
        assert_eq!(take_result(exists_after_write), (StatusCode::Ok, Vec::new(), 1));
        let (status, listed, _) = take_result(list);
        assert_eq!(status, StatusCode::Ok);
        let mut slot_0 = Vec::new();
        slot_0.extend_from_slice(&1_u32.to_le_bytes());
        slot_0.extend_from_slice(&6_u32.to_le_bytes());
        slot_0.extend_from_slice(b"slot_0");
        assert!(listed.starts_with(&slot_0), "one slot named slot_0: {listed:?}");
        assert_eq!(take_result(delete), (StatusCode::Ok, Vec::new(), 0));
        assert_eq!(take_result(exists_after_delete), (StatusCode::Ok, Vec::new(), 0));
    });
}

#[test]
fn resetting_the_administrative_state_discards_save_async_operations() {
    with_temp_save_system(|| {
        let handle = exists_async("slot_0");
        assert_ne!(handle, 0);
        flush_store();
        assert_eq!(acacia_save_async_is_complete(handle), 1);

        reset_administrative_state();

        assert_eq!(acacia_save_async_is_complete(handle), 0);
        assert_eq!(acacia_save_async_dispose(handle), StatusCode::InvalidHandle);

        let next = exists_async("slot_0");
        flush_store();
        assert_ne!(next, handle);
        assert_eq!(take_result(handle).0, StatusCode::InvalidHandle);
        assert_eq!(take_result(next), (StatusCode::Ok, Vec::new(), 0));
    });
}

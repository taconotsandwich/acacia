use super::*;
use acacia_ecs::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_storage::{
    PersistenceFields, PersistenceManager, PersistenceValue, decode_fields, encode_fields,
};
use std::ffi::CString;
use std::mem::MaybeUninit;

fn with_temp_manager<T>(f: impl FnOnce() -> T) -> T {
    let dir = tempfile::tempdir().unwrap();
    let mut world = World::new();
    world.insert_resource(PersistenceManager::filesystem(dir.path(), 3));
    enter_world(&mut world, |_| f()).expect("no world is bound")
}

#[test]
fn save_exists_reports_written_slot() {
    with_temp_manager(|| {
        let mut table = PersistenceFields::new();
        table.insert("score".to_string(), PersistenceValue::Integer(5));
        let encoded = encode_fields(&table).unwrap();

        // SAFETY: `encoded` is a live buffer of `encoded.len()` bytes and the
        // metadata count is zero.
        let status = unsafe {
            acacia_save_write(
                0,
                encoded.as_ptr(),
                encoded.len() as u32,
                std::ptr::null(),
                std::ptr::null(),
                0,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let mut exists = MaybeUninit::uninit();
        let status = acacia_save_exists(0, Some(&mut exists));
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        assert_eq!(unsafe { exists.assume_init() }, 1);
    });
}

#[test]
fn save_outputs_name_a_null_argument() {
    with_temp_manager(|| {
        assert_eq!(acacia_save_exists(0, None), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_exists: null pointer");

        let mut written = MaybeUninit::uninit();
        // SAFETY: `out_buf` is null, so only the size is reported.
        let status =
            unsafe { acacia_save_read(0, std::ptr::null_mut(), 0, Some(&mut written), None) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_schema_version: null pointer");

        // SAFETY: `out_buf` is null, so only the size is reported.
        let status = unsafe { acacia_save_list_slots(std::ptr::null_mut(), 0, None) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_written: null pointer");

        let mut schema_version = MaybeUninit::uninit();
        let mut bool_value = MaybeUninit::uninit();
        // SAFETY: `out_buf` is null, so only the size is reported.
        let status = unsafe {
            acacia_save_async_take(
                0,
                std::ptr::null_mut(),
                0,
                None,
                Some(&mut schema_version),
                Some(&mut bool_value),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_written: null pointer");
    });
}

#[test]
fn save_buffers_name_a_bad_argument() {
    with_temp_manager(|| {
        // SAFETY: a null `data` with a non-zero length is rejected unread.
        let status = unsafe { acacia_options_save(44, std::ptr::null(), 3) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "data: null pointer with length 3");

        let encoded = encode_fields(&PersistenceFields::new()).unwrap();
        let values = [std::ptr::null::<u8>()];
        // SAFETY: a null `metadata_keys` with a non-zero count is rejected
        // unread; `encoded` and `values` are live buffers of their lengths.
        let status = unsafe {
            acacia_save_write(
                0,
                encoded.as_ptr(),
                encoded.len() as u32,
                std::ptr::null(),
                values.as_ptr(),
                1,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            "metadata_keys: null pointer with length 1"
        );

        let words = [0u64; 2];
        let misaligned_keys = words
            .as_ptr()
            .cast::<u8>()
            .wrapping_add(1)
            .cast::<*const u8>();
        // SAFETY: a misaligned `metadata_keys` is rejected unread.
        let status = unsafe {
            acacia_save_write(
                0,
                encoded.as_ptr(),
                encoded.len() as u32,
                misaligned_keys,
                values.as_ptr(),
                1,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            "metadata_keys: misaligned pointer for alignment 8"
        );

        // SAFETY: a null `data` with a non-zero length is rejected unread.
        let handle = unsafe {
            acacia_save_write_async(
                0,
                std::ptr::null(),
                2,
                std::ptr::null(),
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
    with_temp_manager(|| {
        let encoded = encode_fields(&PersistenceFields::new()).unwrap();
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
                    0,
                    encoded.as_ptr(),
                    encoded.len() as u32,
                    keys.as_ptr(),
                    values.as_ptr(),
                    1,
                )
            };
            assert_eq!(status, StatusCode::InvalidArgument);
            assert_eq!(peek_last_error(), error);

            // SAFETY: as for `acacia_save_write` above.
            let handle = unsafe {
                acacia_save_write_async(
                    0,
                    encoded.as_ptr(),
                    encoded.len() as u32,
                    keys.as_ptr(),
                    values.as_ptr(),
                    1,
                )
            };
            assert_eq!(handle, 0);
            assert_eq!(peek_last_error(), error);
        }

        let mut exists = MaybeUninit::uninit();
        assert_eq!(acacia_save_exists(0, Some(&mut exists)), StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        assert_eq!(unsafe { exists.assume_init() }, 0);
    });
}

#[test]
fn save_ffi_requires_explicit_persistence_manager() {
    let mut world = World::new();
    enter_world(&mut world, |scope| {
        let mut table = PersistenceFields::new();
        table.insert("score".to_string(), PersistenceValue::Integer(5));
        let encoded = encode_fields(&table).unwrap();

        // SAFETY: `encoded` is a live buffer of `encoded.len()` bytes and the
        // metadata count is zero.
        let status = unsafe {
            acacia_save_write(
                0,
                encoded.as_ptr(),
                encoded.len() as u32,
                std::ptr::null(),
                std::ptr::null(),
                0,
            )
        };

        assert_eq!(status, StatusCode::MissingRequiredComponent);
        scope.with_mut(|world| assert!(world.get_resource::<PersistenceManager>().is_none()));
    })
    .expect("no world is bound");
}

#[test]
fn options_ffi_round_trips_and_resets_type_data() {
    with_temp_manager(|| {
        let mut table = PersistenceFields::new();
        table.insert("master_volume".to_string(), PersistenceValue::Float(0.75));
        let encoded = encode_fields(&table).unwrap();

        // SAFETY: `encoded` is a live buffer of `encoded.len()` bytes.
        let status = unsafe { acacia_options_save(44, encoded.as_ptr(), encoded.len() as u32) };
        assert_eq!(status, StatusCode::Ok);

        let mut required = MaybeUninit::uninit();
        // SAFETY: `out_buf` is null, so only the size is reported.
        let status =
            unsafe { acacia_options_load(44, std::ptr::null_mut(), 0, Some(&mut required)) };
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        let required = unsafe { required.assume_init() };
        assert!(required > 0);

        let mut out = vec![0u8; required as usize];
        let mut written = MaybeUninit::uninit();
        // SAFETY: `out` is a live buffer of `out.len()` writable bytes.
        let status = unsafe {
            acacia_options_load(44, out.as_mut_ptr(), out.len() as u32, Some(&mut written))
        };
        assert_eq!(status, StatusCode::Ok);
        let decoded = decode_fields(&out).unwrap();
        assert_eq!(
            decoded.get("master_volume"),
            Some(&PersistenceValue::Float(0.75))
        );

        let status = acacia_options_reset(44);
        assert_eq!(status, StatusCode::Ok);
        let mut written = MaybeUninit::uninit();
        // SAFETY: `out_buf` is null, so only the size is reported.
        let status =
            unsafe { acacia_options_load(44, std::ptr::null_mut(), 0, Some(&mut written)) };
        assert_eq!(status, StatusCode::ComponentNotFound);
    });
}

#[test]
fn save_ffi_round_trips_reads_lists_and_deletes_slot() {
    with_temp_manager(|| {
        let mut table = PersistenceFields::new();
        table.insert("score".to_string(), PersistenceValue::Integer(42));
        let encoded = encode_fields(&table).unwrap();

        let key = CString::new("character").unwrap();
        let value = CString::new("Aria").unwrap();
        let keys = [key.as_ptr().cast::<u8>()];
        let values = [value.as_ptr().cast::<u8>()];

        // SAFETY: `encoded` is a live buffer of `encoded.len()` bytes, and
        // `keys` and `values` each hold one live NUL-terminated string.
        let status = unsafe {
            acacia_save_write(
                1,
                encoded.as_ptr(),
                encoded.len() as u32,
                keys.as_ptr(),
                values.as_ptr(),
                1,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let mut required = MaybeUninit::uninit();
        let mut schema_version = MaybeUninit::uninit();
        // SAFETY: `out_buf` is null, so only the size is reported.
        let status = unsafe {
            acacia_save_read(
                1,
                std::ptr::null_mut(),
                0,
                Some(&mut required),
                Some(&mut schema_version),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote both slots.
        let (required, schema_version) =
            unsafe { (required.assume_init(), schema_version.assume_init()) };
        assert_eq!(schema_version, 1);
        assert!(required > 0);

        let mut out = vec![0u8; required as usize];
        let mut written = MaybeUninit::uninit();
        let mut schema_version = MaybeUninit::uninit();
        // SAFETY: `out` is a live buffer of `out.len()` writable bytes.
        let status = unsafe {
            acacia_save_read(
                1,
                out.as_mut_ptr(),
                out.len() as u32,
                Some(&mut written),
                Some(&mut schema_version),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        let decoded = decode_fields(&out).unwrap();
        assert_eq!(decoded.get("score"), Some(&PersistenceValue::Integer(42)));

        let mut required = MaybeUninit::uninit();
        // SAFETY: `out_buf` is null, so only the size is reported.
        let status =
            unsafe { acacia_save_list_slots(std::ptr::null_mut(), 0, Some(&mut required)) };
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        let required = unsafe { required.assume_init() };
        let mut list = vec![0u8; required as usize];
        let mut written = MaybeUninit::uninit();
        // SAFETY: `list` is a live buffer of `list.len()` writable bytes.
        let status = unsafe {
            acacia_save_list_slots(list.as_mut_ptr(), list.len() as u32, Some(&mut written))
        };
        assert_eq!(status, StatusCode::Ok);
        let slots: serde_json::Value = serde_json::from_slice(&list).unwrap();
        assert_eq!(slots[0]["slot_index"], 1);
        assert_eq!(slots[0]["schema_version"], 1);
        assert_eq!(slots[0]["metadata"]["character"], "Aria");

        let status = acacia_save_delete(1);
        assert_eq!(status, StatusCode::Ok);
        let mut exists = MaybeUninit::uninit();
        let status = acacia_save_exists(1, Some(&mut exists));
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        assert_eq!(unsafe { exists.assume_init() }, 0);
    });
}

#[test]
fn save_async_write_and_read_complete_through_handles() {
    with_temp_manager(|| {
        let mut table = PersistenceFields::new();
        table.insert("score".to_string(), PersistenceValue::Integer(99));
        let encoded = encode_fields(&table).unwrap();

        // SAFETY: `encoded` is a live buffer of `encoded.len()` bytes and the
        // metadata count is zero.
        let write_handle = unsafe {
            acacia_save_write_async(
                2,
                encoded.as_ptr(),
                encoded.len() as u32,
                std::ptr::null(),
                std::ptr::null(),
                0,
            )
        };
        assert_ne!(write_handle, 0);
        wait_for_async(write_handle);

        assert_eq!(take_async(write_handle, &mut []), (StatusCode::Ok, 0, 0));

        let read_handle = acacia_save_read_async(2);
        assert_ne!(read_handle, 0);
        wait_for_async(read_handle);

        let (status, required, schema_version) = take_async(read_handle, &mut []);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(schema_version, 1);
        assert!(required > 0);

        let mut out = vec![0u8; required as usize];
        let (status, _, _) = take_async(read_handle, &mut out);
        assert_eq!(status, StatusCode::Ok);
        let decoded = decode_fields(&out).unwrap();
        assert_eq!(decoded.get("score"), Some(&PersistenceValue::Integer(99)));
    });
}

/// Takes an async result into `out` (a null buffer when empty) and returns the
/// status with the written length and schema version.
fn take_async(handle: u64, out: &mut [u8]) -> (StatusCode, u32, u32) {
    let out_buf = if out.is_empty() {
        std::ptr::null_mut()
    } else {
        out.as_mut_ptr()
    };
    let mut written = MaybeUninit::uninit();
    let mut schema_version = MaybeUninit::uninit();
    let mut bool_value = MaybeUninit::uninit();
    // SAFETY: `out_buf` is null or the live `out` buffer of `out.len()` bytes.
    let status = unsafe {
        acacia_save_async_take(
            handle,
            out_buf,
            out.len() as u32,
            Some(&mut written),
            Some(&mut schema_version),
            Some(&mut bool_value),
        )
    };
    assert_eq!(status, StatusCode::Ok);
    // SAFETY: the export returned Ok, so it wrote all three slots.
    unsafe { (status, written.assume_init(), schema_version.assume_init()) }
}

fn wait_for_async(handle: u64) {
    for _ in 0..100 {
        if acacia_save_async_is_complete(handle) != 0 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("save async operation did not complete");
}

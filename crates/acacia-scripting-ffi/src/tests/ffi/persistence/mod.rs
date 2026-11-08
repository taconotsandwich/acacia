use super::*;
use acacia_ecs::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_storage::{
    PersistenceFields, PersistenceManager, PersistenceValue, decode_fields, encode_fields,
};
use std::ffi::CString;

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

        let mut exists = 0;
        let status = unsafe { acacia_save_exists(0, &mut exists) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(exists, 1);
    });
}

#[test]
fn save_ffi_requires_explicit_persistence_manager() {
    let mut world = World::new();
    enter_world(&mut world, |scope| {
        let mut table = PersistenceFields::new();
        table.insert("score".to_string(), PersistenceValue::Integer(5));
        let encoded = encode_fields(&table).unwrap();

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

        let status = unsafe { acacia_options_save(44, encoded.as_ptr(), encoded.len() as u32) };
        assert_eq!(status, StatusCode::Ok);

        let mut required = 0;
        let status = unsafe { acacia_options_load(44, std::ptr::null_mut(), 0, &mut required) };
        assert_eq!(status, StatusCode::Ok);
        assert!(required > 0);

        let mut out = vec![0u8; required as usize];
        let status =
            unsafe { acacia_options_load(44, out.as_mut_ptr(), out.len() as u32, &mut required) };
        assert_eq!(status, StatusCode::Ok);
        let decoded = decode_fields(&out).unwrap();
        assert_eq!(
            decoded.get("master_volume"),
            Some(&PersistenceValue::Float(0.75))
        );

        let status = unsafe { acacia_options_reset(44) };
        assert_eq!(status, StatusCode::Ok);
        let status = unsafe { acacia_options_load(44, std::ptr::null_mut(), 0, &mut required) };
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

        let mut required = 0;
        let mut schema_version = 0;
        let status = unsafe {
            acacia_save_read(
                1,
                std::ptr::null_mut(),
                0,
                &mut required,
                &mut schema_version,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(schema_version, 1);
        assert!(required > 0);

        let mut out = vec![0u8; required as usize];
        let status = unsafe {
            acacia_save_read(
                1,
                out.as_mut_ptr(),
                out.len() as u32,
                &mut required,
                &mut schema_version,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        let decoded = decode_fields(&out).unwrap();
        assert_eq!(decoded.get("score"), Some(&PersistenceValue::Integer(42)));

        let status = unsafe { acacia_save_list_slots(std::ptr::null_mut(), 0, &mut required) };
        assert_eq!(status, StatusCode::Ok);
        let mut list = vec![0u8; required as usize];
        let status =
            unsafe { acacia_save_list_slots(list.as_mut_ptr(), list.len() as u32, &mut required) };
        assert_eq!(status, StatusCode::Ok);
        let slots: serde_json::Value = serde_json::from_slice(&list).unwrap();
        assert_eq!(slots[0]["slot_index"], 1);
        assert_eq!(slots[0]["schema_version"], 1);
        assert_eq!(slots[0]["metadata"]["character"], "Aria");

        let status = unsafe { acacia_save_delete(1) };
        assert_eq!(status, StatusCode::Ok);
        let mut exists = 1;
        let status = unsafe { acacia_save_exists(1, &mut exists) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(exists, 0);
    });
}

#[test]
fn save_async_write_and_read_complete_through_handles() {
    with_temp_manager(|| {
        let mut table = PersistenceFields::new();
        table.insert("score".to_string(), PersistenceValue::Integer(99));
        let encoded = encode_fields(&table).unwrap();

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

        let mut required = 0;
        let mut schema_version = 0;
        let mut bool_value = 0;
        let status = unsafe {
            acacia_save_async_take(
                write_handle,
                std::ptr::null_mut(),
                0,
                &mut required,
                &mut schema_version,
                &mut bool_value,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(required, 0);

        let read_handle = acacia_save_read_async(2);
        assert_ne!(read_handle, 0);
        wait_for_async(read_handle);

        let status = unsafe {
            acacia_save_async_take(
                read_handle,
                std::ptr::null_mut(),
                0,
                &mut required,
                &mut schema_version,
                &mut bool_value,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(schema_version, 1);
        assert!(required > 0);

        let mut out = vec![0u8; required as usize];
        let status = unsafe {
            acacia_save_async_take(
                read_handle,
                out.as_mut_ptr(),
                out.len() as u32,
                &mut required,
                &mut schema_version,
                &mut bool_value,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        let decoded = decode_fields(&out).unwrap();
        assert_eq!(decoded.get("score"), Some(&PersistenceValue::Integer(99)));
    });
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

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_scripting_core::StatusCode;

use super::support::WorldPtrTestGuard;
use crate::ffi::asset::{
    acacia_asset_add_catalog, acacia_asset_resident_count, acacia_asset_type_compatible_ref,
    acacia_asset_type_name_ref, acacia_asset_unload_label,
};

/// Call the resident-count entry point for a catalog type name (lives outside
/// any world borrow so a body can mutate the server between counts).
fn resident_count(type_name: &str) -> i32 {
    unsafe { acacia_asset_resident_count(type_name.as_ptr(), type_name.len() as i32) }
}

#[test]
fn asset_type_name_ref_null_id_returns_negative() {
    let mut buffer = [0u8; 16];
    let len = unsafe {
        acacia_asset_type_name_ref(std::ptr::null(), buffer.as_mut_ptr(), buffer.len() as i32)
    };
    assert_eq!(len, i32::MIN);
}

#[test]
fn asset_type_name_ref_no_world_returns_negative() {
    let bytes = [0u8; 16];
    let mut buffer = [0u8; 16];
    let len = unsafe {
        acacia_asset_type_name_ref(bytes.as_ptr(), buffer.as_mut_ptr(), buffer.len() as i32)
    };
    assert_eq!(len, i32::MIN);
}

#[test]
fn asset_type_compatible_rejects_blank_requested_type() {
    let id = AssetId::new();
    let type_name = " ";
    let result = unsafe {
        acacia_asset_type_compatible_ref(
            id.uuid().as_bytes().as_ptr(),
            type_name.as_ptr(),
            type_name.len() as i32,
        )
    };
    assert_eq!(result, -1);
}

#[test]
fn asset_resident_count_no_world_returns_error() {
    // No world pointer installed -> -1 (the documented failure sentinel).
    assert_eq!(resident_count("acacia.loader.text"), -1);
}

#[test]
fn asset_resident_count_rejects_null_and_empty() {
    let mut world = World::new();
    let server = AssetServer::new();
    world.insert_resource(server);
    let _guard = WorldPtrTestGuard::new(&mut world);

    assert_eq!(
        unsafe { acacia_asset_resident_count(std::ptr::null(), 0) },
        -1
    );
    assert_eq!(resident_count("   "), -1);
}

#[test]
fn add_catalog_null_data_returns_invalid() {
    let status = unsafe { acacia_asset_add_catalog(std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn add_catalog_negative_len_returns_invalid() {
    let data = [0u8; 4];
    let status = unsafe { acacia_asset_add_catalog(data.as_ptr(), -1) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn add_catalog_empty_data_returns_invalid() {
    let data = [0u8; 1];
    let status = unsafe { acacia_asset_add_catalog(data.as_ptr(), 0) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn unload_label_null_returns_negative() {
    let count = unsafe { acacia_asset_unload_label(std::ptr::null(), 0) };
    assert_eq!(count, -1);
}

#[test]
fn unload_label_negative_len_returns_negative() {
    let label = "level_1";
    let count = unsafe { acacia_asset_unload_label(label.as_ptr(), -1) };
    assert_eq!(count, -1);
}

#[test]
fn unload_label_blank_returns_negative() {
    let label = " ";
    let count = unsafe { acacia_asset_unload_label(label.as_ptr(), label.len() as i32) };
    assert_eq!(count, -1);
}

#[test]
fn unload_label_no_world_returns_negative() {
    let label = "level_1";
    let count = unsafe { acacia_asset_unload_label(label.as_ptr(), label.len() as i32) };
    assert_eq!(count, -1);
}

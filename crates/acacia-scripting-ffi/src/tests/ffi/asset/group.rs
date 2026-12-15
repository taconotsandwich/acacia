use acacia_core::{AssetId, PackCompression};
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_loader::binary_catalog::BinaryCatalog;
use acacia_loader::catalog::{CatalogEntry, GroupDescriptor, GroupId};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;

use super::support::with_bound_world;

use crate::ffi::asset::{
    acacia_asset_group_dispose, acacia_asset_group_error_count, acacia_asset_group_error_id,
    acacia_asset_group_error_message, acacia_asset_group_failed_count, acacia_asset_group_has_failed,
    acacia_asset_group_is_complete, acacia_asset_group_loaded_count, acacia_asset_group_total_count,
    acacia_asset_load_group, acacia_asset_load_label, acacia_asset_preload,
};
use acacia_scripting_core::abi::out_value;

/// Call the by-label load entry point for `label`.
fn load_label(label: &str, out: Out<'_, u64>) -> StatusCode {
    // SAFETY: `label` is a live UTF-8 string of `label.len()` bytes.
    unsafe { acacia_asset_load_label(label.as_ptr(), label.len() as i32, out) }
}

/// Call the preload entry point for `label`.
fn preload(label: &str, out: Out<'_, u64>) -> StatusCode {
    // SAFETY: `label` is a live UTF-8 string of `label.len()` bytes.
    unsafe { acacia_asset_preload(label.as_ptr(), label.len() as i32, out) }
}

#[test]
fn asset_load_label_null_returns_invalid() {
    // SAFETY: a null pointer with length 0 is the empty buffer.
    let (status, _) = out_value(|out| unsafe { acacia_asset_load_label(std::ptr::null(), 0, out) });
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_label_null_out_returns_invalid() {
    assert_eq!(load_label("level_1", Out::null()), StatusCode::InvalidArgument);
}

#[test]
fn asset_load_label_negative_len_returns_invalid() {
    let label = "level_1";
    // SAFETY: the export rejects the negative length before reading `label`.
    let (status, _) = out_value(|out| unsafe { acacia_asset_load_label(label.as_ptr(), -1, out) });
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_label_blank_returns_invalid() {
    let mut out = 0_u64;
    assert_eq!(load_label(" ", Out::from(&mut out)), StatusCode::InvalidArgument);
}

#[test]
fn asset_load_label_no_world_returns_error() {
    let mut out = 0_u64;
    assert_eq!(load_label("level_1", Out::from(&mut out)), StatusCode::InternalError);
}

#[test]
fn group_is_complete_invalid_returns_negative() {
    let complete = acacia_asset_group_is_complete(99999);
    assert_eq!(complete, -1);
}

#[test]
fn group_has_failed_invalid_returns_negative() {
    let failed = acacia_asset_group_has_failed(99999);
    assert_eq!(failed, -1);
}

#[test]
fn group_counts_invalid_return_negative() {
    assert_eq!(acacia_asset_group_total_count(99999), -1);
    assert_eq!(acacia_asset_group_loaded_count(99999), -1);
    assert_eq!(acacia_asset_group_failed_count(99999), -1);
    assert_eq!(acacia_asset_group_error_count(99999), -1);
}

#[test]
fn group_error_invalid_returns_error() {
    let (status, _) = out_value(|out| acacia_asset_group_error_id(99999, 0, out));
    assert_eq!(status, StatusCode::InvalidArgument);

    let mut bytes = [0u8; 16];
    // SAFETY: `bytes` is `bytes.len()` writable bytes.
    let len = unsafe { acacia_asset_group_error_message(99999, 0, bytes.as_mut_ptr(), bytes.len() as i32) };
    assert_eq!(len, -1);

    // SAFETY: the export rejects the negative length before writing `bytes`.
    let len = unsafe { acacia_asset_group_error_message(99999, 0, bytes.as_mut_ptr(), -1) };
    assert_eq!(len, -1);
}

#[test]
fn group_error_negative_index_returns_error() {
    let (status, _) = out_value(|out| acacia_asset_group_error_id(99999, -1, out));
    assert_eq!(status, StatusCode::InvalidArgument);

    let mut bytes = [0u8; 16];
    // SAFETY: `bytes` is `bytes.len()` writable bytes.
    let len = unsafe { acacia_asset_group_error_message(99999, -1, bytes.as_mut_ptr(), bytes.len() as i32) };
    assert_eq!(len, -1);
}

#[test]
fn group_dispose_invalid_returns_error() {
    let status = acacia_asset_group_dispose(99999);
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn preload_null_label_returns_invalid() {
    // SAFETY: a null pointer with length 0 is the empty buffer.
    let (status, _) = out_value(|out| unsafe { acacia_asset_preload(std::ptr::null(), 0, out) });
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn preload_null_out_returns_invalid() {
    assert_eq!(preload("level_1", Out::null()), StatusCode::InvalidArgument);
}

#[test]
fn preload_negative_len_returns_invalid() {
    let label = "level_1";
    // SAFETY: the export rejects the negative length before reading `label`.
    let (status, _) = out_value(|out| unsafe { acacia_asset_preload(label.as_ptr(), -1, out) });
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn preload_blank_label_returns_invalid() {
    let mut out = 0_u64;
    assert_eq!(preload(" ", Out::from(&mut out)), StatusCode::InvalidArgument);
}

#[test]
fn preload_no_world_returns_error() {
    let mut out = 0_u64;
    assert_eq!(preload("level_1", Out::from(&mut out)), StatusCode::InternalError);
}

#[test]
fn load_group_null_out_returns_invalid() {
    let status = acacia_asset_load_group(1, Out::null());
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn load_group_no_world_returns_error() {
    let (status, _) = out_value(|out| acacia_asset_load_group(1, out));
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn a_label_group_reports_its_unloadable_asset_as_error_zero() {
    let type_name = "acacia.test.unregistered";
    let entry = CatalogEntry {
        asset_id: AssetId::new(),
        type_name: type_name.to_owned(),
        content_group: GroupId(1),
        offset: 0,
        compressed_size: 0,
        uncompressed_size: 0,
        dependencies: Vec::new(),
        keys: vec!["project://assets/broken.acaciadata".to_owned()],
        labels: vec!["broken".to_owned()],
    };
    let group = GroupDescriptor {
        id: GroupId(1),
        file: "broken.bin".to_owned(),
        compression: PackCompression::None,
        always_loaded: false,
    };
    let encoded = BinaryCatalog::encode(std::slice::from_ref(&entry), &[group]).unwrap();
    let mut server = AssetServer::new();
    server.add_catalog(BinaryCatalog::from_bytes(&encoded).unwrap());
    let mut world = World::new();
    world.insert_resource(server);
    let (status, handle) = with_bound_world(&mut world, || out_value(|out| load_label("broken", out)));
    assert_eq!(status, StatusCode::Ok);

    let counts = [
        acacia_asset_group_total_count(handle),
        acacia_asset_group_failed_count(handle),
        acacia_asset_group_error_count(handle),
    ];
    assert_eq!(counts, [1, 1, 1]);
    assert_eq!(
        out_value(|out| acacia_asset_group_error_id(handle, 0, out)),
        (StatusCode::Ok, *entry.asset_id.uuid().as_bytes())
    );
    for index in [-1, 1] {
        let (status, _) = out_value(|out| acacia_asset_group_error_id(handle, index, out));
        assert_eq!(status, StatusCode::InvalidArgument, "error {index}");
    }
    let mut message = [0_u8; 512];
    // SAFETY: `message` is `message.len()` writable bytes.
    let length = unsafe { acacia_asset_group_error_message(handle, 0, message.as_mut_ptr(), message.len() as i32) };
    let text = std::str::from_utf8(&message[..length as usize]).unwrap();
    assert!(text.contains(type_name), "{text}");
    assert_eq!(acacia_asset_group_dispose(handle), StatusCode::Ok);
}

use acacia_core::{Asset, AssetId, AssetState, PackCompression};
use acacia_ecs::World;
use acacia_loader::binary_catalog::BinaryCatalog;
use acacia_loader::catalog::{CatalogEntry, GroupDescriptor, GroupId};
use acacia_loader::{AssetServer, Bytes, BytesLoader, Text, TextLoader};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::assets::release_asset_handle;

use super::support::with_bound_world;
use crate::ffi::asset::{
    acacia_asset_get_loaded_ref, acacia_asset_load, acacia_asset_load_ref, acacia_asset_reload_ref,
};
use acacia_ffi_abi::Out;
use acacia_ffi_abi::out_value;

/// Load `key` through the by-key entry point into a fresh handle slot.
fn load(key: &[u8]) -> StatusCode {
    let mut out = 0_u64;
    // SAFETY: `key` is a live slice of `key.len()` bytes.
    unsafe { acacia_asset_load(key.as_ptr(), key.len() as i32, Out::from(&mut out)) }
}

#[test]
fn asset_load_null_key_returns_invalid() {
    // SAFETY: a null pointer with length 0 is the empty buffer.
    let (status, _) = out_value(|out| unsafe { acacia_asset_load(std::ptr::null(), 0, out) });
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_null_out_returns_invalid() {
    let key = "test";
    // SAFETY: `key` is a live UTF-8 string of `key.len()` bytes.
    let status = unsafe { acacia_asset_load(key.as_ptr(), key.len() as i32, Out::null()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_negative_len_returns_invalid() {
    let key = "test";
    // SAFETY: the export rejects the negative length before reading `key`.
    let (status, _) = out_value(|out| unsafe { acacia_asset_load(key.as_ptr(), -1, out) });
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_blank_key_returns_invalid() {
    assert_eq!(load(b" "), StatusCode::InvalidArgument);
}

#[test]
fn asset_load_non_utf8_key_returns_invalid() {
    // A lone continuation byte: the key never becomes a `&str`, so the call is
    // refused before any world is consulted.
    assert_eq!(load(&[0x80]), StatusCode::InvalidArgument);
}

#[test]
fn asset_load_no_world_returns_error() {
    assert_eq!(load(b"textures/hero.png"), StatusCode::InternalError);
}

#[test]
fn asset_load_ref_null_id_returns_invalid() {
    let (status, _) = out_value(|out| acacia_asset_load_ref(None, out));
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_ref_null_out_returns_invalid() {
    let bytes = [0u8; 16];
    let status = acacia_asset_load_ref(Some(&bytes), Out::null());
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_ref_empty_id_returns_invalid() {
    let bytes = [0u8; 16];
    let (status, _) = out_value(|out| acacia_asset_load_ref(Some(&bytes), out));
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_load_ref_no_world_returns_error() {
    let id = AssetId::new();
    let (status, _) = out_value(|out| acacia_asset_load_ref(Some(id.value().as_bytes()), out));
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn asset_reload_ref_negative_len_returns_invalid() {
    let id = AssetId::new();
    let data = b"after";
    // SAFETY: the export rejects the negative length before reading `data`.
    let status = unsafe { acacia_asset_reload_ref(Some(id.value().as_bytes()), data.as_ptr(), -1) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_reload_ref_null_id_returns_invalid() {
    let data = b"after";
    // SAFETY: `data` is a live slice of `data.len()` bytes.
    let status = unsafe { acacia_asset_reload_ref(None, data.as_ptr(), data.len() as i32) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn asset_reload_ref_no_world_returns_error() {
    let id = *AssetId::new().value().as_bytes();
    let data = b"after";
    // SAFETY: `data` is a live slice of `data.len()` bytes.
    let status = unsafe { acacia_asset_reload_ref(Some(&id), data.as_ptr(), data.len() as i32) };
    assert_eq!(status, StatusCode::InternalError);
}

fn get_loaded(id: AssetId, requested_type: &str) -> (StatusCode, u64) {
    out_value(|out| {
        // SAFETY: `requested_type` is a live UTF-8 string of `requested_type.len()` bytes.
        unsafe {
            acacia_asset_get_loaded_ref(
                Some(id.value().as_bytes()),
                requested_type.as_ptr(),
                requested_type.len() as i32,
                out,
            )
        }
    })
}

#[test]
fn asset_get_loaded_ref_validates_arguments_and_world() {
    let id = AssetId::new();
    let text_type = Text::TYPE_NAME;
    // SAFETY: pointers and lengths match the tested invalid argument cases.
    unsafe {
        assert_eq!(
            acacia_asset_get_loaded_ref(
                Some(id.value().as_bytes()),
                text_type.as_ptr(),
                text_type.len() as i32,
                Out::null(),
            ),
            StatusCode::InvalidArgument
        );
        let (status, _) =
            out_value(|out| acacia_asset_get_loaded_ref(Some(id.value().as_bytes()), text_type.as_ptr(), -1, out));
        assert_eq!(status, StatusCode::InvalidArgument);
        let (status, _) =
            out_value(|out| acacia_asset_get_loaded_ref(None, text_type.as_ptr(), text_type.len() as i32, out));
        assert_eq!(status, StatusCode::InvalidArgument);
        let (status, _) = out_value(|out| {
            acacia_asset_get_loaded_ref(Some(&[0u8; 16]), text_type.as_ptr(), text_type.len() as i32, out)
        });
        assert_eq!(status, StatusCode::InvalidArgument);
        let (status, _) =
            out_value(|out| acacia_asset_get_loaded_ref(Some(id.value().as_bytes()), b" ".as_ptr(), 1, out));
        assert_eq!(status, StatusCode::InvalidArgument);
        let unknown = "not.a.known.type";
        let (status, _) = out_value(|out| {
            acacia_asset_get_loaded_ref(Some(id.value().as_bytes()), unknown.as_ptr(), unknown.len() as i32, out)
        });
        assert_eq!(status, StatusCode::InvalidArgument);
    }
    let (status, _) = get_loaded(id, text_type);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn asset_get_loaded_ref_returns_loaded_without_starting_a_load_and_checks_type() {
    let loaded_id = AssetId::new();
    let unloaded_id = AssetId::new();
    let failed_id = AssetId::new();
    let anonymous_id = AssetId::new();
    let entries = [
        (loaded_id, "project://assets/loaded.txt", Text::TYPE_NAME),
        (unloaded_id, "project://assets/unloaded.txt", Text::TYPE_NAME),
        (failed_id, "project://assets/failed.txt", Text::TYPE_NAME),
    ]
    .map(|(asset_id, key, type_name)| CatalogEntry {
        asset_id,
        type_name: type_name.to_owned(),
        content_group: GroupId(1),
        offset: 0,
        compressed_size: 0,
        uncompressed_size: 0,
        dependencies: Vec::new(),
        keys: vec![key.to_owned()],
        labels: Vec::new(),
    });
    let group = GroupDescriptor {
        id: GroupId(1),
        file: "group.bin".to_owned(),
        compression: PackCompression::None,
        always_loaded: false,
    };
    let catalog = BinaryCatalog::from_bytes(&BinaryCatalog::encode(&entries, &[group]).unwrap()).unwrap();

    let mut server = AssetServer::new();
    server.register_loader(TextLoader);
    server.register_loader(BytesLoader);
    server.add_catalog(catalog);
    assert_eq!(
        server.load_from_bytes::<Text>(loaded_id, b"hello").state(),
        AssetState::Loaded
    );
    assert_eq!(
        server.load_from_bytes::<Text>(failed_id, &[0xff, 0xfe]).state(),
        AssetState::Failed
    );
    assert_eq!(
        server.load_from_bytes::<Bytes>(anonymous_id, &[7, 8]).state(),
        AssetState::Loaded
    );

    let mut world = World::new();
    world.insert_resource(server);

    with_bound_world(&mut world, || {
        // Unloaded catalog asset returns Ok + 0 and does NOT start a load.
        assert_eq!(get_loaded(unloaded_id, Text::TYPE_NAME), (StatusCode::Ok, 0));
        // Failed asset returns Ok + 0.
        assert_eq!(get_loaded(failed_id, Text::TYPE_NAME), (StatusCode::Ok, 0));
        // Wrong type returns Ok + 0.
        assert_eq!(get_loaded(loaded_id, Bytes::TYPE_NAME), (StatusCode::Ok, 0));
        // Loaded catalog asset returns Ok + non-zero handle.
        let (status, handle) = get_loaded(loaded_id, Text::TYPE_NAME);
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(handle, 0);
        release_asset_handle(handle).unwrap();
        // Loaded anonymous asset (not in catalog) also resolves by resident type name.
        let (status, anon_handle) = get_loaded(anonymous_id, Bytes::TYPE_NAME);
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(anon_handle, 0);
        release_asset_handle(anon_handle).unwrap();
    });

    assert!(
        world
            .resource::<AssetServer>()
            .get_untyped_handle(unloaded_id)
            .is_none(),
        "acacia_asset_get_loaded_ref must not start a load for an unloaded asset"
    );
}

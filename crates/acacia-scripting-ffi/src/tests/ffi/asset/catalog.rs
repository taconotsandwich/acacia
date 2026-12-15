use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::IdOut;

use super::support::with_bound_world;
use crate::ffi::asset::{
    acacia_asset_add_catalog, acacia_asset_resident_count, acacia_asset_resolve_key, acacia_asset_type_compatible_ref,
    acacia_asset_type_name_ref, acacia_asset_unload_label,
};
use acacia_scripting_core::abi::Out;

/// Call the resident-count entry point for a catalog type name (lives outside
/// any world borrow so a body can mutate the server between counts).
fn resident_count(type_name: &str) -> i32 {
    // SAFETY: `type_name` is a live UTF-8 string of `type_name.len()` bytes.
    unsafe { acacia_asset_resident_count(type_name.as_ptr(), type_name.len() as i32) }
}

fn resolve_key(key: &str, out: IdOut<'_>) -> StatusCode {
    // SAFETY: `key` is a live UTF-8 string of `key.len()` bytes.
    unsafe { acacia_asset_resolve_key(key.as_ptr(), key.len() as i32, out) }
}

fn type_compatible(id: AssetId, requested_type: &str) -> i32 {
    // SAFETY: `requested_type` is a live UTF-8 string of `requested_type.len()` bytes.
    unsafe {
        acacia_asset_type_compatible_ref(
            Some(id.uuid().as_bytes()),
            requested_type.as_ptr(),
            requested_type.len() as i32,
        )
    }
}

#[test]
fn asset_type_name_ref_null_id_returns_negative() {
    let mut buffer = [0u8; 16];
    // SAFETY: `buffer` is `buffer.len()` writable bytes.
    let len = unsafe { acacia_asset_type_name_ref(None, buffer.as_mut_ptr(), buffer.len() as i32) };
    assert_eq!(len, i32::MIN);
}

#[test]
fn asset_type_name_ref_no_world_returns_negative() {
    let bytes = [0u8; 16];
    let mut buffer = [0u8; 16];
    // SAFETY: `buffer` is `buffer.len()` writable bytes.
    let len = unsafe { acacia_asset_type_name_ref(Some(&bytes), buffer.as_mut_ptr(), buffer.len() as i32) };
    assert_eq!(len, i32::MIN);
}

#[test]
fn asset_type_compatible_rejects_blank_requested_type() {
    let id = AssetId::new();
    let type_name = " ";
    // SAFETY: `type_name` is a live UTF-8 string of `type_name.len()` bytes.
    let result = unsafe {
        acacia_asset_type_compatible_ref(Some(id.uuid().as_bytes()), type_name.as_ptr(), type_name.len() as i32)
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
    with_bound_world(&mut world, || {
        assert_eq!(
            // SAFETY: null with a zero `type_name_len` is the case `acacia_asset_resident_count`
            // allows (`type_name_len` is 0), so `utf8` reads nothing and the export refuses the
            // empty name.
            unsafe { acacia_asset_resident_count(std::ptr::null(), 0) },
            -1
        );
        assert_eq!(resident_count("   "), -1);
    });
}

#[test]
fn add_catalog_null_data_returns_invalid() {
    // SAFETY: a null pointer with length 0 is the empty buffer.
    let status = unsafe { acacia_asset_add_catalog(std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn add_catalog_negative_len_returns_invalid() {
    let data = [0u8; 4];
    // SAFETY: the export rejects the negative length before reading `data`.
    let status = unsafe { acacia_asset_add_catalog(data.as_ptr(), -1) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn add_catalog_empty_data_returns_invalid() {
    let data = [0u8; 1];
    // SAFETY: `data` is live and the export reads 0 bytes of it.
    let status = unsafe { acacia_asset_add_catalog(data.as_ptr(), 0) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn unload_label_null_returns_negative() {
    // SAFETY: a null pointer with length 0 is the empty buffer.
    let count = unsafe { acacia_asset_unload_label(std::ptr::null(), 0) };
    assert_eq!(count, -1);
}

#[test]
fn unload_label_negative_len_returns_negative() {
    let label = "level_1";
    // SAFETY: the export rejects the negative length before reading `label`.
    let count = unsafe { acacia_asset_unload_label(label.as_ptr(), -1) };
    assert_eq!(count, -1);
}

#[test]
fn unload_label_blank_returns_negative() {
    let label = " ";
    // SAFETY: `label` is a live UTF-8 string of `label.len()` bytes.
    let count = unsafe { acacia_asset_unload_label(label.as_ptr(), label.len() as i32) };
    assert_eq!(count, -1);
}

#[test]
fn unload_label_no_world_returns_negative() {
    let label = "level_1";
    // SAFETY: `label` is a live UTF-8 string of `label.len()` bytes.
    let count = unsafe { acacia_asset_unload_label(label.as_ptr(), label.len() as i32) };
    assert_eq!(count, -1);
}

#[test]
fn resolve_key_copies_full_uuid_without_loading_and_preserves_output_on_failure() {
    use acacia_core::PackCompression;
    use acacia_loader::binary_catalog::BinaryCatalog;
    use acacia_loader::catalog::{CatalogEntry, GroupDescriptor, GroupId};
    let id = AssetId::new();
    let key = "project://assets/hero.png#sprite/idle.acaciadata";
    let entry = CatalogEntry {
        asset_id: id,
        type_name: "acacia.render2d.sprite".to_owned(),
        content_group: GroupId(1),
        offset: 0,
        compressed_size: 0,
        uncompressed_size: 0,
        dependencies: Vec::new(),
        keys: vec![key.to_owned()],
        labels: Vec::new(),
    };
    let group = GroupDescriptor {
        id: GroupId(1),
        file: "unavailable.bin".to_owned(),
        compression: PackCompression::None,
        always_loaded: false,
    };
    let catalog = BinaryCatalog::from_bytes(&BinaryCatalog::encode(&[entry], &[group]).unwrap()).unwrap();
    let mut world = World::new();
    let mut server = AssetServer::new();
    server.add_catalog(catalog);
    world.insert_resource(server);
    with_bound_world(&mut world, || {
        let mut output = [0xA5; 16];
        assert_eq!(resolve_key(key, Out::from(&mut output)), StatusCode::Ok);
        assert_eq!(output, *id.uuid().as_bytes());
        assert_eq!(resident_count("acacia.render2d.sprite"), 0);

        let mut untouched = [0xA5; 16];
        let missing = "project://assets/missing.png";
        assert_eq!(
            resolve_key(missing, Out::from(&mut untouched)),
            StatusCode::InvalidArgument
        );
        assert_eq!(untouched, [0xA5; 16]);
        // SAFETY: a null pointer with length 0 is the empty buffer.
        let status = unsafe { acacia_asset_resolve_key(std::ptr::null(), 0, Out::from(&mut untouched)) };
        assert_eq!(status, StatusCode::InvalidArgument);
        // SAFETY: the export rejects the negative length before reading `key`.
        let status = unsafe { acacia_asset_resolve_key(key.as_ptr(), -1, Out::from(&mut untouched)) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(resolve_key(key, Out::null()), StatusCode::InvalidArgument);
        assert_eq!(untouched, [0xA5; 16]);
    });
}

#[test]
fn resolve_ui_catalog_keys_without_loading_payloads() {
    use acacia_core::PackCompression;
    use acacia_loader::binary_catalog::BinaryCatalog;
    use acacia_loader::catalog::{CatalogEntry, GroupDescriptor, GroupId};

    struct TestUiPackage;

    let stylesheet_type = "acacia.uicore.cascadingstylesheets";
    let document_type = "acacia.uicore.compileduidocument";
    acacia_scripting_core::requested_assets::register::<TestUiPackage>(&[
        "acacia.uicore.cascadingstylesheets",
        "acacia.uicore.compileduidocument",
    ]);
    let entries = [
        ("project://assets/ui/menu.css", stylesheet_type),
        ("project://assets/ui/menu.html", document_type),
    ]
    .map(|(key, type_name)| CatalogEntry {
        asset_id: AssetId::new(),
        type_name: type_name.to_owned(),
        content_group: GroupId(1),
        offset: 0,
        compressed_size: 16,
        uncompressed_size: 16,
        dependencies: Vec::new(),
        keys: vec![key.to_owned()],
        labels: Vec::new(),
    });
    let group = GroupDescriptor {
        id: GroupId(1),
        file: "unavailable-ui.bin".to_owned(),
        compression: PackCompression::None,
        always_loaded: false,
    };
    let catalog = BinaryCatalog::from_bytes(&BinaryCatalog::encode(&entries, &[group]).unwrap()).unwrap();
    let mut world = World::new();
    let mut server = AssetServer::new();
    server.add_catalog(catalog);
    world.insert_resource(server);

    with_bound_world(&mut world, || {
        for entry in &entries {
            let mut output = [0; 16];
            assert_eq!(resolve_key(&entry.keys[0], Out::from(&mut output)), StatusCode::Ok);
            assert_eq!(output, *entry.asset_id.uuid().as_bytes());
            assert_eq!(type_compatible(entry.asset_id, &entry.type_name), 1);
            assert_eq!(resident_count(&entry.type_name), 0);
        }
        assert_eq!(type_compatible(entries[0].asset_id, document_type), 0);
    });
}

/// A packaged build answers a managed load from its baked catalog, and the
/// managed wrappers for audio source graphs and language variants ask by these
/// ids. Each entry must satisfy a request for its own type and no other.
#[test]
fn packaged_catalog_answers_audio_graph_and_language_requests() {
    use acacia_core::PackCompression;
    use acacia_loader::binary_catalog::BinaryCatalog;
    use acacia_loader::catalog::{CatalogEntry, GroupDescriptor, GroupId};
    struct TestAudioPackage;

    const REQUESTED: &[&str] = &["acacia.audio.sourcegraph", "acacia.audio.audiolanguagevariants"];
    acacia_scripting_core::requested_assets::register::<TestAudioPackage>(REQUESTED);
    let requested = REQUESTED;
    let entries: Vec<CatalogEntry> = requested
        .iter()
        .map(|type_name| CatalogEntry {
            asset_id: AssetId::new(),
            type_name: (*type_name).to_owned(),
            content_group: GroupId(1),
            offset: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            dependencies: Vec::new(),
            keys: vec![format!("project://assets/audio/{type_name}.acaciadata")],
            labels: Vec::new(),
        })
        .collect();
    let group = GroupDescriptor {
        id: GroupId(1),
        file: "audio.bin".to_owned(),
        compression: PackCompression::None,
        always_loaded: false,
    };
    let catalog = BinaryCatalog::from_bytes(&BinaryCatalog::encode(&entries, &[group]).unwrap()).unwrap();
    let mut world = World::new();
    let mut server = AssetServer::new();
    server.add_catalog(catalog);
    world.insert_resource(server);
    with_bound_world(&mut world, || {
        for entry in &entries {
            for &request in requested {
                assert_eq!(
                    type_compatible(entry.asset_id, request),
                    i32::from(request == entry.type_name),
                    "{} answering a request for {request}",
                    entry.type_name
                );
            }
        }
    });
}

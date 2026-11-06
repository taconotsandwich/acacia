use acacia_scripting_core::StatusCode;
use acacia_scripting_core::data_dispatch::DataDispatcher;
use acacia_scripting_core::data_store::DataAssetStore;

use super::*;

fn bake(source: &str) -> Vec<u8> {
    let value = toml::from_str(source).expect("test source parses");
    acacia_binary::binary_value::encode(&value)
}

fn decode_table(payload: &[u8]) -> acacia_binary::Table {
    match acacia_binary::binary_value::decode(payload).expect("test payload decodes") {
        acacia_binary::Value::Table(table) => table,
        _ => panic!("test payload root is not a table"),
    }
}

#[test]
fn extract_type_name_reads_baked_payload() {
    let payload = bake("type = \"WeaponStats\"\nDamage = 25.0");
    assert_eq!(extract_type_name(&payload), Ok("WeaponStats".to_owned()));
}

#[test]
fn extract_type_name_rejects_source_text() {
    assert!(extract_type_name(b"type = \"WeaponStats\"\n").is_err());
}

#[test]
fn extract_type_name_requires_type_field() {
    let payload = bake("Damage = 25.0");
    assert!(extract_type_name(&payload).is_err());
}

#[test]
fn register_type_null_ptr() {
    let status = unsafe { acacia_data_register_type(1, std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn register_type_negative_len() {
    let name = "Test";
    let status = unsafe { acacia_data_register_type(1, name.as_ptr(), -1) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn load_null_ptr() {
    let status = unsafe { acacia_data_load(std::ptr::null(), 0, std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn load_ref_null_ptr() {
    let status = unsafe { acacia_data_load_ref(std::ptr::null()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn evict_null_ptr() {
    let status = unsafe { acacia_data_evict(std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn reload_null_ptr() {
    let status = unsafe { acacia_data_reload(std::ptr::null(), 0, std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn load_no_world_returns_internal_error() {
    acacia_scripting_core::ffi::world_ptr::clear_world_ptr();
    let id = "test-id";
    let payload = bake("type = \"X\"\n");
    let status = unsafe {
        acacia_data_load(
            id.as_ptr(),
            id.len() as i32,
            payload.as_ptr(),
            payload.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn evict_no_world_returns_internal_error() {
    acacia_scripting_core::ffi::world_ptr::clear_world_ptr();
    let id = "test-id";
    let status = unsafe { acacia_data_evict(id.as_ptr(), id.len() as i32) };
    assert_eq!(status, StatusCode::InternalError);
}

// ---------------------------------------------------------------
// pre_cache_acaciadata
// ---------------------------------------------------------------

use std::sync::Mutex;

// Tests share global state (thread-local world pointer + global
// borrow tracker + LOAD_CALLS sink), so they must not run in
// parallel. Acquiring this mutex on entry serializes them.
static PRE_CACHE_TEST_LOCK: Mutex<()> = Mutex::new(());

static LOAD_CALLS: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());

unsafe extern "C" fn test_load_fn(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    _type_id: u64,
    payload_ptr: *const u8,
    payload_len: i32,
) -> i32 {
    // SAFETY: the data asset loader passes `asset_id_ptr` readable for
    // `asset_id_len` bytes.
    let id_bytes = unsafe { std::slice::from_raw_parts(asset_id_ptr, asset_id_len as usize) };
    let id = std::str::from_utf8(id_bytes).unwrap().to_owned();
    // SAFETY: the data asset loader passes `payload_ptr` readable for
    // `payload_len` bytes.
    let payload = unsafe { std::slice::from_raw_parts(payload_ptr, payload_len as usize) }.to_vec();
    LOAD_CALLS.lock().unwrap().push((id, payload));
    0
}

unsafe extern "C" fn failing_load_fn(
    _asset_id_ptr: *const u8,
    _asset_id_len: i32,
    _type_id: u64,
    _payload_ptr: *const u8,
    _payload_len: i32,
) -> i32 {
    1
}

fn build_server_with(
    entries: &[(acacia_core::AssetId, &str, Vec<u8>, Vec<&str>)],
) -> acacia_loader::AssetServer {
    use acacia_loader::catalog::{CatalogEntry, GroupDescriptor, GroupId, TomlCatalog};
    use acacia_loader::{AssetServer, MemoryProvider};

    let group = GroupDescriptor {
        id: GroupId(1),
        file: "test.bin".to_string(),
        compression: acacia_loader::Compression::None,
        always_loaded: false,
    };

    let toml_entries: Vec<CatalogEntry> = entries
        .iter()
        .map(|(id, key, bytes, labels)| CatalogEntry {
            asset_id: *id,
            type_name: "MobStatsData".to_string(),
            content_group: GroupId(1),
            offset: 0,
            compressed_size: bytes.len() as u32,
            uncompressed_size: bytes.len() as u32,
            dependencies: Vec::new(),
            keys: vec![key.to_string()],
            labels: labels.iter().map(|l| l.to_string()).collect(),
        })
        .collect();

    let toml_string = build_toml_catalog_string(std::slice::from_ref(&group), &toml_entries);
    let catalog = TomlCatalog::from_toml(&toml_string).expect("test catalog parses");

    let mut provider = MemoryProvider::new();
    for (id, _, bytes, _) in entries {
        provider.insert(*id, bytes.clone());
    }

    let mut server = AssetServer::new();
    server.add_catalog(catalog);
    server.add_provider(provider);
    server
}

fn build_toml_catalog_string(
    groups: &[acacia_loader::catalog::GroupDescriptor],
    entries: &[acacia_loader::catalog::CatalogEntry],
) -> String {
    let mut out = String::from("schema = 1\n\n");
    for g in groups {
        out.push_str(&format!(
            "[[groups]]\nid = {}\nfile = \"{}\"\ncompression = \"none\"\n\n",
            g.id.0, g.file
        ));
    }
    for e in entries {
        out.push_str(&format!(
                "[[entries]]\nasset_id = \"{}\"\ntype_name = \"{}\"\ncontent_group = {}\noffset = {}\ncompressed_size = {}\nuncompressed_size = {}\nkeys = [{}]\nlabels = [{}]\n\n",
                e.asset_id,
                e.type_name,
                e.content_group.0,
                e.offset,
                e.compressed_size,
                e.uncompressed_size,
                e.keys.iter().map(|k| format!("\"{k}\"")).collect::<Vec<_>>().join(", "),
                e.labels.iter().map(|l| format!("\"{l}\"")).collect::<Vec<_>>().join(", "),
            ));
    }
    out
}

fn reset_for_test() {
    acacia_scripting_core::ffi::world_ptr::clear_world_ptr();
    LOAD_CALLS.lock().unwrap().clear();
}

fn install_test_data_bridge(world: &mut acacia_ecs::World, managed_types: &[&str]) {
    let mut store = DataAssetStore::new();
    for (index, name) in managed_types.iter().enumerate() {
        store.register_type(index as u64 + 1, (*name).to_string());
    }
    world.insert_resource(store);
    world.insert_resource(DataDispatcher {
        load: Some(test_load_fn),
        evict: None,
        reload: None,
    });
}

#[test]
fn pre_cache_populates_dispatcher_for_acaciadata_entries() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    reset_for_test();

    let id_data = acacia_core::AssetId::new();
    let id_other = acacia_core::AssetId::new();

    let mut server = build_server_with(&[
        (
            id_data,
            "project://assets/mobs/rat.acaciadata",
            bake("type = \"MobStatsData\"\nhp = 25\n"),
            vec!["startup"],
        ),
        (
            id_other,
            "project://assets/sprites/rat.png",
            b"\x89PNG".to_vec(),
            vec!["startup"],
        ),
    ]);
    // Drop and rebuild without provider check; the server above is fine.
    let _ = &mut server;

    let mut world = acacia_ecs::World::new();
    world.insert_resource(server);
    install_test_data_bridge(&mut world, &["MobStatsData"]);

    let count = pre_cache_acaciadata(&mut world, None).unwrap();
    assert_eq!(count, 1, "only the .acaciadata entry should pre-cache");

    let calls = LOAD_CALLS.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, id_data.to_string());
    let table = decode_table(&calls[0].1);
    assert_eq!(table["type"].as_str(), Some("MobStatsData"));
    assert_eq!(table["hp"].as_integer(), Some(25));
}

#[test]
fn pre_cache_label_filter_skips_unmatched_entries() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    reset_for_test();

    let id_a = acacia_core::AssetId::new();
    let id_b = acacia_core::AssetId::new();

    let server = build_server_with(&[
        (
            id_a,
            "project://assets/mobs/rat.acaciadata",
            bake("type = \"MobStatsData\"\nhp = 25\n"),
            vec!["startup"],
        ),
        (
            id_b,
            "project://assets/mobs/wolf.acaciadata",
            bake("type = \"MobStatsData\"\nhp = 40\n"),
            vec!["level_2"],
        ),
    ]);

    let mut world = acacia_ecs::World::new();
    world.insert_resource(server);
    install_test_data_bridge(&mut world, &["MobStatsData"]);

    let count = pre_cache_acaciadata(&mut world, Some("startup")).unwrap();
    assert_eq!(count, 1);

    let calls = LOAD_CALLS.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, id_a.to_string());
}

#[test]
fn pre_cache_excludes_unregistered_native_data_types() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    reset_for_test();

    let id = acacia_core::AssetId::new();
    let server = build_server_with(&[(
        id,
        "project://assets/native/material.acaciadata",
        bake("type = \"MobStatsData\"\nhp = 25\n"),
        vec![],
    )]);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(server);
    install_test_data_bridge(&mut world, &[]);

    assert_eq!(pre_cache_acaciadata(&mut world, None).unwrap(), 0);
    assert!(LOAD_CALLS.lock().unwrap().is_empty());
}

#[test]
fn pre_cache_boots_a_project_with_no_managed_data_types() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    reset_for_test();

    let id = acacia_core::AssetId::new();
    let server = build_server_with(&[(
        id,
        "project://assets/settings/player.acaciadata",
        bake("type = \"MobStatsData\"\nhp = 25\n"),
        vec![],
    )]);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(server);
    // A project whose C# declares no [AcaciaData] type never calls
    // RegisterDataType, so no DataAssetStore is ever inserted.
    world.insert_resource(DataDispatcher {
        load: Some(test_load_fn),
        evict: None,
        reload: None,
    });

    assert_eq!(pre_cache_acaciadata(&mut world, None).unwrap(), 0);
    assert!(world.get_resource::<DataAssetStore>().is_none());
    assert!(LOAD_CALLS.lock().unwrap().is_empty());
}

#[test]
fn pre_cache_propagates_managed_load_failure() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    reset_for_test();

    let id = acacia_core::AssetId::new();
    let server = build_server_with(&[(
        id,
        "project://assets/data/invalid.acaciadata",
        bake("type = \"MobStatsData\"\nhp = 25\n"),
        vec![],
    )]);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(server);
    install_test_data_bridge(&mut world, &["MobStatsData"]);
    world.insert_resource(DataDispatcher {
        load: Some(failing_load_fn),
        evict: None,
        reload: None,
    });

    let error = pre_cache_acaciadata(&mut world, None).unwrap_err();
    assert!(error.contains(&id.to_string()));
}

#[test]
fn pre_cache_requires_an_asset_server() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    reset_for_test();

    let mut world = acacia_ecs::World::new();
    install_test_data_bridge(&mut world, &["MobStatsData"]);
    let error = pre_cache_acaciadata(&mut world, None).unwrap_err();
    assert!(error.contains("requires AssetServer"));
    assert!(LOAD_CALLS.lock().unwrap().is_empty());
}

#[test]
fn pre_cache_refuses_to_clobber_active_world_pointer() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    reset_for_test();

    let id = acacia_core::AssetId::new();
    let server = build_server_with(&[(
        id,
        "project://assets/mobs/rat.acaciadata",
        bake("type = \"MobStatsData\"\nhp = 25\n"),
        vec![],
    )]);

    let mut world = acacia_ecs::World::new();
    world.insert_resource(server);
    install_test_data_bridge(&mut world, &["MobStatsData"]);

    let outer_world_ptr = &mut world as *mut acacia_ecs::World;
    assert!(acacia_scripting_core::ffi::world_ptr::set_world_ptr(
        outer_world_ptr
    ));

    let error = pre_cache_acaciadata(&mut world, None).unwrap_err();
    assert!(error.contains("outside every script dispatch window"));
    assert!(LOAD_CALLS.lock().unwrap().is_empty());

    acacia_scripting_core::ffi::world_ptr::clear_world_ptr();
}

#[test]
fn pre_cache_project_settings_missing_dir_is_noop() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    reset_for_test();

    let dir = tempfile::tempdir().unwrap();
    let mut world = acacia_ecs::World::new();
    // No settings/project/ subdirectory exists under the temp data dir.
    let count = pre_cache_project_settings(&mut world, dir.path()).unwrap();
    assert_eq!(count, 0);
    assert!(LOAD_CALLS.lock().unwrap().is_empty());
}

#[test]
fn pre_cache_project_settings_caches_under_stable_settings_id() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    reset_for_test();

    let dir = tempfile::tempdir().unwrap();
    let settings_dir = dir.path().join("settings/player");
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("player.acaciadata"),
        bake("type = \"PlayerSettings\"\ndefault_width = 1280\n"),
    )
    .unwrap();
    // A non-.acaciadata sibling must be ignored.
    std::fs::write(settings_dir.join("notes.txt"), "ignore me").unwrap();

    let mut world = acacia_ecs::World::new();
    let mut registry = acacia_app::SettingsRegistry::new();
    registry.register::<acacia_app::PlayerConfig>();
    world.insert_resource(registry);
    install_test_data_bridge(&mut world, &["PlayerSettings"]);

    let count = pre_cache_project_settings(&mut world, dir.path()).unwrap();
    assert_eq!(count, 1);

    let calls = LOAD_CALLS.lock().unwrap();
    assert_eq!(calls.len(), 1);
    // Cached under the stable id the managed `ProjectSettings.Get<T>()` looks
    // up -- AssetId::from_stable_name("settings://player").
    assert_eq!(
        calls[0].0,
        acacia_core::AssetId::from_stable_name("settings://player").to_string()
    );
    let table = decode_table(&calls[0].1);
    assert_eq!(table["type"].as_str(), Some("PlayerSettings"));
    assert_eq!(table["default_width"].as_integer(), Some(1280));
}

#[test]
fn pre_cache_project_settings_rejects_scope_mismatch() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    reset_for_test();

    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("settings/project");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::write(
        project_dir.join("player.acaciadata"),
        bake("type = \"PlayerSettings\"\ndefault_width = 111\n"),
    )
    .unwrap();

    let mut registry = acacia_app::SettingsRegistry::new();
    registry.register::<acacia_app::PlayerConfig>();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(registry);
    install_test_data_bridge(&mut world, &["PlayerSettings"]);

    let error = pre_cache_project_settings(&mut world, dir.path()).unwrap_err();
    assert!(error.contains("requires player scope"));
    assert!(LOAD_CALLS.lock().unwrap().is_empty());
}

#[test]
fn pre_cache_project_settings_excludes_native_only_provider() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    reset_for_test();

    let dir = tempfile::tempdir().unwrap();
    let settings_dir = dir.path().join("settings/player");
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("player.acaciadata"),
        bake("type = \"PlayerSettings\"\ndefault_width = 1280\n"),
    )
    .unwrap();

    let mut registry = acacia_app::SettingsRegistry::new();
    registry.register::<acacia_app::PlayerConfig>();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(registry);
    install_test_data_bridge(&mut world, &[]);

    assert_eq!(
        pre_cache_project_settings(&mut world, dir.path()).unwrap(),
        0
    );
    assert!(LOAD_CALLS.lock().unwrap().is_empty());
}

#[test]
fn pre_cache_project_settings_rejects_ambiguous_managed_only_keys() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    reset_for_test();

    let dir = tempfile::tempdir().unwrap();
    for scope in ["project", "player"] {
        let settings_dir = dir.path().join("settings").join(scope);
        std::fs::create_dir_all(&settings_dir).unwrap();
        std::fs::write(
            settings_dir.join("custom.acaciadata"),
            bake("type = \"CustomSettings\"\nvalue = 1\n"),
        )
        .unwrap();
    }

    let mut world = acacia_ecs::World::new();
    install_test_data_bridge(&mut world, &["CustomSettings"]);

    let error = pre_cache_project_settings(&mut world, dir.path()).unwrap_err();
    assert!(error.contains("duplicate runtime settings key 'custom'"));
    assert!(LOAD_CALLS.lock().unwrap().is_empty());
}

#[test]
fn load_forwards_the_baked_payload_unchanged() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    reset_for_test();

    let payload = bake("type = \"MobStatsData\"\nhp = 25\nspeed = 1.5\n");

    let mut world = acacia_ecs::World::new();
    world.insert_resource(DataDispatcher {
        load: Some(test_load_fn),
        evict: None,
        reload: None,
    });

    let world_raw = &mut world as *mut acacia_ecs::World;
    assert!(acacia_scripting_core::ffi::world_ptr::set_world_ptr(
        world_raw
    ));

    let asset_id = "baked-asset";
    let status = unsafe {
        acacia_data_load(
            asset_id.as_ptr(),
            asset_id.len() as i32,
            payload.as_ptr(),
            payload.len() as i32,
        )
    };
    acacia_scripting_core::ffi::world_ptr::clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);

    {
        let calls = LOAD_CALLS.lock().unwrap();
        assert_eq!(calls.len(), 1, "load must reach the managed bridge once");
        assert_eq!(calls[0].0, asset_id);
        assert_eq!(calls[0].1, payload, "load received the exact baked bytes");
    }

    // The type name stored for the asset came from the binary envelope.
    let store = world
        .get_resource::<DataAssetStore>()
        .expect("DataAssetStore created");
    let entry = store.get(asset_id).expect("baked asset entry inserted");
    assert_eq!(entry.type_name, "MobStatsData");
    assert_eq!(entry.payload, payload);
}

#[cfg(feature = "acacia-input")]
mod input_identity;

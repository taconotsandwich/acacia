use acacia_scripting_core::data_dispatch::DataDispatcher;
use acacia_scripting_core::data_store::DataAssetStore;
use acacia_scripting_core::StatusCode;

use super::*;

#[test]
fn extract_type_name_basic() {
    let toml = "type = \"WeaponStats\"\nDamage = 25.0";
    assert_eq!(extract_type_name(toml), Some("WeaponStats".to_owned()));
}

#[test]
fn extract_type_name_with_spaces() {
    let toml = "  type  =  \"MyType\"  \n";
    assert_eq!(extract_type_name(toml), Some("MyType".to_owned()));
}

#[test]
fn extract_type_name_missing() {
    let toml = "Damage = 25.0\nRange = 50.0";
    assert_eq!(extract_type_name(toml), None);
}

#[test]
fn extract_type_name_with_comment() {
    let toml = "# comment\ntype = \"Stats\"\n";
    assert_eq!(extract_type_name(toml), Some("Stats".to_owned()));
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
    let toml = "type = \"X\"\n";
    let status = unsafe {
        acacia_data_load(
            id.as_ptr(),
            id.len() as i32,
            toml.as_ptr(),
            toml.len() as i32,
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

#[test]
fn strip_type_line_removes_type() {
    let toml = "type = \"InputActionMapAsset\"\ndefault_scheme = \"KBM\"\n";
    let stripped = strip_type_line(toml);
    assert!(!stripped.contains("type"));
    assert!(stripped.contains("default_scheme"));
}

#[test]
fn strip_type_line_preserves_other_lines() {
    let toml = "# comment\ntype = \"X\"\nfoo = 1\nbar = 2\n";
    let stripped = strip_type_line(toml);
    assert!(stripped.contains("# comment"));
    assert!(stripped.contains("foo = 1"));
    assert!(stripped.contains("bar = 2"));
    assert!(!stripped.contains("type"));
}

#[test]
fn strip_type_line_no_type() {
    let toml = "foo = 1\nbar = 2\n";
    let stripped = strip_type_line(toml);
    assert!(stripped.contains("foo = 1"));
    assert!(stripped.contains("bar = 2"));
}

#[test]
fn strip_type_line_preserves_nested_type_fields() {
    // The root `type` envelope is removed, but per-table `type = "..."` fields (e.g. an
    // input action's value type) live inside tables and must survive -- otherwise the
    // downstream InputConfig parse fails on a missing required `type` field.
    let toml = "type = \"InputActionMapAsset\"\n\
                    [maps.Gameplay.actions.Move]\n\
                    type = \"Vector2\"\n\
                    [[maps.Gameplay.actions.Move.bindings]]\n\
                    composite = \"Wasd\"\n";
    let stripped = strip_type_line(toml);
    assert!(!stripped.contains("InputActionMapAsset"));
    assert!(stripped.contains("type = \"Vector2\""));
    assert!(stripped.contains("[maps.Gameplay.actions.Move]"));
    assert!(stripped.contains("composite = \"Wasd\""));
}

// ---------------------------------------------------------------
// pre_cache_acaciadata
// ---------------------------------------------------------------

use std::sync::Mutex;

// Tests share global state (thread-local world pointer + global
// borrow tracker + LOAD_CALLS sink), so they must not run in
// parallel. Acquiring this mutex on entry serializes them.
static PRE_CACHE_TEST_LOCK: Mutex<()> = Mutex::new(());

static LOAD_CALLS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

// Raw-bytes sink for the binary-payload load test: unlike `test_load_fn`, it does
// not assume the payload is UTF-8 (a binary `AVAL` value is not).
static LOAD_CALLS_BINARY: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());

unsafe extern "C" fn test_load_fn(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    _type_id: u64,
    toml_ptr: *const u8,
    toml_len: i32,
) -> i32 {
    let id = std::str::from_utf8(std::slice::from_raw_parts(
        asset_id_ptr,
        asset_id_len as usize,
    ))
    .unwrap()
    .to_owned();
    let toml = std::str::from_utf8(std::slice::from_raw_parts(toml_ptr, toml_len as usize))
        .unwrap()
        .to_owned();
    LOAD_CALLS.lock().unwrap().push((id, toml));
    0
}

unsafe extern "C" fn test_load_fn_raw(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    _type_id: u64,
    payload_ptr: *const u8,
    payload_len: i32,
) -> i32 {
    let id = std::str::from_utf8(std::slice::from_raw_parts(
        asset_id_ptr,
        asset_id_len as usize,
    ))
    .unwrap()
    .to_owned();
    let payload = std::slice::from_raw_parts(payload_ptr, payload_len as usize).to_vec();
    LOAD_CALLS_BINARY.lock().unwrap().push((id, payload));
    0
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
    LOAD_CALLS_BINARY.lock().unwrap().clear();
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
            b"type = \"MobStatsData\"\nhp = 25\n".to_vec(),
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
    world.insert_resource(DataDispatcher {
        load: Some(test_load_fn),
        evict: None,
        reload: None,
    });

    let count = pre_cache_acaciadata(&mut world, None);
    assert_eq!(count, 1, "only the .acaciadata entry should pre-cache");

    let calls = LOAD_CALLS.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, id_data.to_string());
    assert!(calls[0].1.contains("MobStatsData"));
    assert!(calls[0].1.contains("hp = 25"));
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
            b"type = \"MobStatsData\"\nhp = 25\n".to_vec(),
            vec!["startup"],
        ),
        (
            id_b,
            "project://assets/mobs/wolf.acaciadata",
            b"type = \"MobStatsData\"\nhp = 40\n".to_vec(),
            vec!["level_2"],
        ),
    ]);

    let mut world = acacia_ecs::World::new();
    world.insert_resource(server);
    world.insert_resource(DataDispatcher {
        load: Some(test_load_fn),
        evict: None,
        reload: None,
    });

    let count = pre_cache_acaciadata(&mut world, Some("startup"));
    assert_eq!(count, 1);

    let calls = LOAD_CALLS.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, id_a.to_string());
}

#[test]
fn pre_cache_with_no_assetserver_is_noop() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    reset_for_test();

    let mut world = acacia_ecs::World::new();
    let count = pre_cache_acaciadata(&mut world, None);
    assert_eq!(count, 0);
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
        b"type = \"MobStatsData\"\nhp = 25\n".to_vec(),
        vec![],
    )]);

    let mut world = acacia_ecs::World::new();
    world.insert_resource(server);
    world.insert_resource(DataDispatcher {
        load: Some(test_load_fn),
        evict: None,
        reload: None,
    });

    let outer_world_ptr = &mut world as *mut acacia_ecs::World;
    assert!(acacia_scripting_core::ffi::world_ptr::set_world_ptr(
        outer_world_ptr
    ));

    let count = pre_cache_acaciadata(&mut world, None);
    assert_eq!(count, 0, "pre_cache must refuse when world ptr already set");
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
    let count = pre_cache_project_settings(&mut world, dir.path());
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
    let settings_dir = dir.path().join("settings/project");
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
            settings_dir.join("render_pipeline.acaciadata"),
            "type = \"AcaciaRenderPipelineAsset\"\ndefault_camera3d_renderer = \"c21532d2-6a12-49a7-9ce7-aa4cbe8c071c\"\n",
        )
        .unwrap();
    // A non-.acaciadata sibling must be ignored.
    std::fs::write(settings_dir.join("notes.txt"), "ignore me").unwrap();

    let mut world = acacia_ecs::World::new();
    world.insert_resource(DataDispatcher {
        load: Some(test_load_fn),
        evict: None,
        reload: None,
    });

    let count = pre_cache_project_settings(&mut world, dir.path());
    assert_eq!(count, 1);

    let calls = LOAD_CALLS.lock().unwrap();
    assert_eq!(calls.len(), 1);
    // Cached under the stable id the managed `ProjectSettings.Get<T>()` looks
    // up -- AssetId::from_stable_name("settings://render_pipeline").
    assert_eq!(
        calls[0].0,
        acacia_core::AssetId::from_stable_name("settings://render_pipeline").to_string()
    );
    assert!(calls[0].1.contains("AcaciaRenderPipelineAsset"));
    assert!(calls[0].1.contains("default_camera3d_renderer"));
}

#[test]
fn pre_cache_project_settings_uses_the_registered_native_scope() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    reset_for_test();

    let dir = tempfile::tempdir().unwrap();
    let project_dir = dir.path().join("settings/project");
    let player_dir = dir.path().join("settings/player");
    std::fs::create_dir_all(&project_dir).unwrap();
    std::fs::create_dir_all(&player_dir).unwrap();
    std::fs::write(
        project_dir.join("player.acaciadata"),
        "type = \"PlayerSettings\"\ndefault_width = 111\n",
    )
    .unwrap();
    std::fs::write(
        player_dir.join("player.acaciadata"),
        "type = \"PlayerSettings\"\ndefault_width = 222\n",
    )
    .unwrap();

    let mut registry = acacia_app::SettingsRegistry::new();
    registry.register::<acacia_app::PlayerConfig>();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(registry);
    world.insert_resource(DataDispatcher {
        load: Some(test_load_fn),
        evict: None,
        reload: None,
    });

    assert_eq!(pre_cache_project_settings(&mut world, dir.path()), 1);
    let calls = LOAD_CALLS.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].1.contains("default_width = 222"));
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
            "type = \"CustomSettings\"\nvalue = 1\n",
        )
        .unwrap();
    }

    let mut world = acacia_ecs::World::new();
    world.insert_resource(DataDispatcher {
        load: Some(test_load_fn),
        evict: None,
        reload: None,
    });

    assert_eq!(pre_cache_project_settings(&mut world, dir.path()), 0);
    assert!(LOAD_CALLS.lock().unwrap().is_empty());
}

// ---------------------------------------------------------------
// Binary AVAL payload read path (additive; text stays the default)
// ---------------------------------------------------------------

#[test]
fn extract_type_name_any_agrees_across_text_and_binary() {
    let mut table = toml::map::Map::new();
    table.insert(
        "type".to_string(),
        toml::Value::String("MobStatsData".to_string()),
    );
    table.insert("hp".to_string(), toml::Value::Integer(25));
    let binary = acacia_loader::binary_value::encode(&toml::Value::Table(table));

    // The format-aware extractor reads the same type name from either encoding.
    assert_eq!(
        extract_type_name_any(b"type = \"MobStatsData\"\nhp = 25\n"),
        Some("MobStatsData".to_owned())
    );
    assert_eq!(
        extract_type_name_any(&binary),
        Some("MobStatsData".to_owned())
    );
    // A binary payload missing the `type` envelope yields None, like the text scan.
    let untyped = acacia_loader::binary_value::encode(&toml::Value::Table(toml::map::Map::new()));
    assert_eq!(extract_type_name_any(&untyped), None);
}

#[test]
fn load_reads_binary_aval_payload_like_text() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    reset_for_test();

    // The same logical asset, built as a binary AVAL value via the shared encoder.
    let mut table = toml::map::Map::new();
    table.insert(
        "type".to_string(),
        toml::Value::String("MobStatsData".to_string()),
    );
    table.insert("hp".to_string(), toml::Value::Integer(25));
    table.insert("speed".to_string(), toml::Value::Float(1.5));
    let binary = acacia_loader::binary_value::encode(&toml::Value::Table(table));

    // The binary payload is not valid UTF-8, so the old text-only gate would have
    // rejected it -- the sniff must skip the gate and forward the raw bytes.
    assert!(std::str::from_utf8(&binary).is_err());

    let mut world = acacia_ecs::World::new();
    world.insert_resource(DataDispatcher {
        load: Some(test_load_fn_raw),
        evict: None,
        reload: None,
    });

    let world_raw = &mut world as *mut acacia_ecs::World;
    assert!(acacia_scripting_core::ffi::world_ptr::set_world_ptr(
        world_raw
    ));

    let asset_id = "binary-asset";
    let status = unsafe {
        acacia_data_load(
            asset_id.as_ptr(),
            asset_id.len() as i32,
            binary.as_ptr(),
            binary.len() as i32,
        )
    };
    acacia_scripting_core::ffi::world_ptr::clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);

    // load_fn was reached exactly once with the raw AVAL bytes, unchanged.
    {
        let calls = LOAD_CALLS_BINARY.lock().unwrap();
        assert_eq!(calls.len(), 1, "binary load must reach load_fn once");
        assert_eq!(calls[0].0, asset_id);
        assert_eq!(calls[0].1, binary, "load_fn received the raw AVAL bytes");
    }

    // The type name stored for the asset came from the binary envelope.
    let store = world
        .get_resource::<DataAssetStore>()
        .expect("DataAssetStore created");
    let entry = store.get(asset_id).expect("binary asset entry inserted");
    assert_eq!(entry.type_name, "MobStatsData");
}

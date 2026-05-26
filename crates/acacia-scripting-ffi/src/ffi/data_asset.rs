use acacia_input::config::InputConfig;
use acacia_input::InputResource;

use acacia_scripting_core::data_dispatch::DataDispatcher;
use acacia_scripting_core::data_store::{DataAssetEntry, DataAssetStore};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world_read;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::asset_database;
use acacia_scripting_core::StatusCode;

const INPUT_ACTION_MAP_ASSET_TYPE: &str = "InputActionMapAsset";

/// Register a data asset type from C# so the engine knows about it.
///
/// # Safety
///
/// `name_ptr` must point to valid UTF-8 bytes of length `name_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_data_register_type(
    type_id: u64,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    if name_ptr.is_null() || name_len < 0 {
        set_last_error("invalid name pointer or length");
        return StatusCode::InvalidArgument;
    }

    let name = match std::str::from_utf8(std::slice::from_raw_parts(name_ptr, name_len as usize)) {
        Ok(s) => s.to_owned(),
        Err(_) => {
            set_last_error("name is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        if world.get_resource::<DataAssetStore>().is_none() {
            world.insert_resource(DataAssetStore::new());
        }
        // Registration noted; actual data type mapping is resolved in C#
        let _ = (type_id, name);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Load a .acaciadata file by passing its contents to the C# DataBridge.
///
/// # Safety
///
/// All pointer/length pairs must be valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_data_load(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    toml_ptr: *const u8,
    toml_len: i32,
) -> StatusCode {
    if asset_id_ptr.is_null() || asset_id_len < 0 || toml_ptr.is_null() || toml_len < 0 {
        set_last_error("invalid pointer or length");
        return StatusCode::InvalidArgument;
    }

    let asset_id = match std::str::from_utf8(std::slice::from_raw_parts(
        asset_id_ptr,
        asset_id_len as usize,
    )) {
        Ok(s) => s.to_owned(),
        Err(_) => {
            set_last_error("asset_id is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    let toml = match std::str::from_utf8(std::slice::from_raw_parts(toml_ptr, toml_len as usize)) {
        Ok(s) => s.to_owned(),
        Err(_) => {
            set_last_error("toml is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    // Extract type name from TOML (simple line-by-line scan for type = "...")
    let type_name = match extract_type_name(&toml) {
        Some(n) => n,
        None => {
            set_last_error("missing 'type' field in .acaciadata");
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        let load_fn = match world.get_resource::<DataDispatcher>().and_then(|d| d.load) {
            Some(f) => f,
            None => {
                set_last_error("data dispatcher not initialized");
                return StatusCode::InternalError;
            }
        };

        // Call into C# to create and populate the instance
        let result = unsafe {
            load_fn(
                asset_id.as_ptr(),
                asset_id.len() as i32,
                0, // type_id resolved by C# from type name
                toml.as_ptr(),
                toml.len() as i32,
            )
        };

        if result != 0 {
            set_last_error("managed data load failed");
            return StatusCode::InternalError;
        }

        // For InputActionMapAsset, parse the config and merge into InputResource.
        if type_name == INPUT_ACTION_MAP_ASSET_TYPE {
            let body = strip_type_line(&toml);
            match InputConfig::from_asset_toml(&body) {
                Ok(config) => {
                    if world.get_resource::<InputResource>().is_none() {
                        world.insert_resource(InputResource::new());
                    }
                    let input = world.resource_mut::<InputResource>();
                    match config.build(&mut input.interner) {
                        Ok((map_set, _acc, _cap)) => {
                            input.merge_maps(map_set);
                        }
                        Err(e) => {
                            set_last_error(&format!("input config build failed: {e}"));
                            return StatusCode::InternalError;
                        }
                    }
                }
                Err(e) => {
                    set_last_error(&format!("input config parse failed: {e}"));
                    return StatusCode::InternalError;
                }
            }
        }

        // Store entry on Rust side
        if world.get_resource::<DataAssetStore>().is_none() {
            world.insert_resource(DataAssetStore::new());
        }
        let store = world.resource_mut::<DataAssetStore>();
        store.insert(DataAssetEntry {
            asset_id,
            type_name,
            type_id: 0,
            toml_source: toml,
        });

        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Load a .acaciadata file by stable asset ID.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
#[no_mangle]
pub unsafe extern "C" fn acacia_data_load_ref(asset_id_ptr: *const u8) -> StatusCode {
    if asset_id_ptr.is_null() {
        set_last_error("null data asset id pointer");
        return StatusCode::InvalidArgument;
    }

    let bytes = unsafe { std::slice::from_raw_parts(asset_id_ptr, 16) };
    let uuid = uuid::Uuid::from_bytes(bytes.try_into().unwrap());
    let id_string = uuid.to_string();
    let asset_id = acacia_core::AssetId::from_uuid(uuid);

    // Route through the live AssetServer so native and browser-wasm
    // hit the same path: catalog lookup -> provider fetch. Read-only
    // borrow — fetch_raw_bytes only consults the catalog and provider.
    // Falls back to filesystem read when no AssetServer is registered
    // (e.g. unit tests that drive the FFI directly without the runtime).
    let toml_bytes: Vec<u8> = match with_world_read(|world| {
        world
            .get_resource::<acacia_loader::AssetServer>()
            .map(|server| server.fetch_raw_bytes(asset_id))
    }) {
        Some(Some(Ok(bytes))) => bytes,
        Some(Some(Err(err))) => {
            set_last_error(&format!("data asset fetch failed for {id_string}: {err}"));
            return StatusCode::InternalError;
        }
        _ => {
            // No live AssetServer — fall back to filesystem path lookup so
            // headless test fixtures keep working. Browser-wasm always has
            // an AssetServer, so this branch is never taken on the web.
            let Some(path) = asset_database::path_for_asset_id(&id_string) else {
                set_last_error(&format!("data asset id not found: {id_string}"));
                return StatusCode::InternalError;
            };
            let full_path = if std::path::Path::new(&path).is_absolute() {
                std::path::PathBuf::from(&path)
            } else if let Some(root) = asset_database::get_project_assets_path() {
                root.join(&path)
            } else {
                std::path::PathBuf::from(&path)
            };
            match std::fs::read(&full_path) {
                Ok(bytes) => bytes,
                Err(err) => {
                    set_last_error(&format!("failed to read data asset file: {err}"));
                    return StatusCode::InternalError;
                }
            }
        }
    };

    unsafe {
        acacia_data_load(
            id_string.as_ptr(),
            id_string.len() as i32,
            toml_bytes.as_ptr(),
            toml_bytes.len() as i32,
        )
    }
}

/// Evict a data asset from both Rust and C# caches.
///
/// # Safety
///
/// `asset_id_ptr` must point to valid UTF-8 bytes of length `asset_id_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_data_evict(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
) -> StatusCode {
    if asset_id_ptr.is_null() || asset_id_len < 0 {
        set_last_error("invalid pointer or length");
        return StatusCode::InvalidArgument;
    }

    let asset_id = match std::str::from_utf8(std::slice::from_raw_parts(
        asset_id_ptr,
        asset_id_len as usize,
    )) {
        Ok(s) => s.to_owned(),
        Err(_) => {
            set_last_error("asset_id is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        if let Some(evict_fn) = world.get_resource::<DataDispatcher>().and_then(|d| d.evict) {
            unsafe {
                evict_fn(asset_id.as_ptr(), asset_id.len() as i32);
            }
        }

        if world.get_resource::<DataAssetStore>().is_none() {
            world.insert_resource(DataAssetStore::new());
        }
        let store = world.resource_mut::<DataAssetStore>();
        store.remove(&asset_id);

        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Hot-reload a data asset by re-parsing its TOML into the existing C# instance.
///
/// # Safety
///
/// All pointer/length pairs must be valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_data_reload(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    toml_ptr: *const u8,
    toml_len: i32,
) -> StatusCode {
    if asset_id_ptr.is_null() || asset_id_len < 0 || toml_ptr.is_null() || toml_len < 0 {
        set_last_error("invalid pointer or length");
        return StatusCode::InvalidArgument;
    }

    let asset_id = match std::str::from_utf8(std::slice::from_raw_parts(
        asset_id_ptr,
        asset_id_len as usize,
    )) {
        Ok(s) => s.to_owned(),
        Err(_) => {
            set_last_error("asset_id is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    let toml = match std::str::from_utf8(std::slice::from_raw_parts(toml_ptr, toml_len as usize)) {
        Ok(s) => s.to_owned(),
        Err(_) => {
            set_last_error("toml is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        let reload_fn = match world
            .get_resource::<DataDispatcher>()
            .and_then(|d| d.reload)
        {
            Some(f) => f,
            None => {
                set_last_error("data dispatcher not initialized");
                return StatusCode::InternalError;
            }
        };

        let result = unsafe {
            reload_fn(
                asset_id.as_ptr(),
                asset_id.len() as i32,
                toml.as_ptr(),
                toml.len() as i32,
            )
        };

        if result != 0 {
            set_last_error("managed data reload failed");
            return StatusCode::InternalError;
        }

        // For InputActionMapAsset, re-parse and re-merge input config.
        let is_input_asset = world
            .get_resource::<DataAssetStore>()
            .and_then(|s| s.get(&asset_id))
            .map(|e| e.type_name == INPUT_ACTION_MAP_ASSET_TYPE)
            .unwrap_or(false);

        if is_input_asset {
            let body = strip_type_line(&toml);
            if let Ok(config) = InputConfig::from_asset_toml(&body) {
                if let Some(input) = world.get_resource_mut::<InputResource>() {
                    if let Ok((map_set, _acc, _cap)) = config.build(&mut input.interner) {
                        input.merge_maps(map_set);
                    }
                }
            }
        }

        // Update stored TOML source
        if let Some(store) = world.get_resource_mut::<DataAssetStore>() {
            if let Some(entry) = store.by_id.get_mut(&asset_id) {
                entry.toml_source = toml;
            }
        }

        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Strip the `type = "..."` line from a TOML string, leaving the rest for
/// direct parsing as an InputConfig.
fn strip_type_line(toml: &str) -> String {
    toml.lines()
        .filter(|line| {
            let t = line.trim();
            !(t.starts_with("type") && t.contains('=') && t.contains('"'))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn extract_type_name(toml: &str) -> Option<String> {
    for line in toml.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') || trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("type") {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('=') {
                let rest = rest.trim();
                if rest.starts_with('"') && rest.ends_with('"') && rest.len() >= 2 {
                    return Some(rest[1..rest.len() - 1].to_owned());
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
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
}

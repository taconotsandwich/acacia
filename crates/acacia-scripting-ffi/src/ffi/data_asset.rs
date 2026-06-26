#[cfg(feature = "engine-package-input")]
use acacia_input::config::InputConfig;
#[cfg(feature = "engine-package-input")]
use acacia_input::InputResource;

use acacia_scripting_core::data_dispatch::DataDispatcher;
use acacia_scripting_core::data_store::{DataAssetEntry, DataAssetStore};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world_read;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::asset_database;
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::StatusCode;

#[cfg(feature = "engine-package-input")]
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

        #[cfg(feature = "engine-package-input")]
        {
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

    // Route through the live AssetServer so loading uses the runtime path:
    // catalog lookup -> provider fetch. Read-only borrow — fetch_raw_bytes
    // only consults the catalog and provider.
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
            // headless test fixtures keep working.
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

        #[cfg(feature = "engine-package-input")]
        {
            // For InputActionMapAsset, re-parse and re-merge input config.
            let is_input_asset = world
                .get_resource::<DataAssetStore>()
                .and_then(|s| s.get(&asset_id))
                .map(|e| e.type_name == INPUT_ACTION_MAP_ASSET_TYPE)
                .unwrap_or(false);

            if is_input_asset {
                let body = strip_type_line(&toml);
                let config = match InputConfig::from_asset_toml(&body) {
                    Ok(config) => config,
                    Err(e) => {
                        set_last_error(&format!("input config parse failed: {e}"));
                        return StatusCode::InternalError;
                    }
                };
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
#[cfg(any(feature = "engine-package-input", test))]
fn strip_type_line(toml: &str) -> String {
    // Remove only the root-level `type = "..."` envelope line (the asset type the catalog
    // dispatches on). A TOML table header ends the root section: per-table `type = "..."`
    // fields below it -- e.g. an input action's `type = "Vector2"` -- are real config data
    // and must be preserved for the downstream parser.
    let mut in_tables = false;
    let mut stripped = false;
    toml.lines()
        .filter(|line| {
            let t = line.trim();
            if t.starts_with('[') {
                in_tables = true;
            }
            if !in_tables
                && !stripped
                && t.starts_with("type")
                && t.contains('=')
                && t.contains('"')
            {
                stripped = true;
                return false;
            }
            true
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

/// Pre-cache every `.acaciadata` catalog entry into the managed
/// `DataBridge._cache` before any script callback can run.
///
/// Scripts that call `Assets.Load<T : AcaciaData>` from inside an `Update`
/// callback would otherwise hit the nested-FFI re-entrance path: the
/// dispatch holds a parent borrow on `&mut World`, and the managed
/// load_fn callback can deadlock if it tries to re-enter while
/// `acacia_data_load` already holds `with_world_mut`. Pre-caching at
/// boot side-steps the whole shape: scripts find the data already in
/// `DataBridge.GetCached` and never re-enter FFI.
///
/// Must be invoked from the runtime bootstrap *after* the managed
/// runtime is initialized (so `DataBridge._typesByName` is populated by
/// the source-generated `RegisterDataType` calls) and *before*
/// `attach_pending_managed_scripts` or startup-node load.
///
/// `label` filters by `CatalogEntry::labels`; `None` means every
/// `.acaciadata` entry across all registered catalogs.
///
/// Returns the number of assets successfully cached. Entries with a
/// `.acaciadata` extension whose `type` header isn't a registered
/// AcaciaData subclass are logged at debug and skipped; fetch failures
/// are also debug-logged and skipped. The loop never aborts early.
pub fn pre_cache_acaciadata(world: &mut acacia_ecs::World, label: Option<&str>) -> usize {
    let ids: Vec<acacia_core::AssetId> = match world.get_resource::<acacia_loader::AssetServer>() {
        Some(server) => server.entry_ids_matching(|entry| {
            is_acaciadata_entry(entry)
                && match label {
                    Some(l) => entry.labels.iter().any(|x| x == l),
                    None => true,
                }
        }),
        None => {
            tracing::debug!("pre_cache_acaciadata: no AssetServer in world; skipping");
            return 0;
        }
    };

    if ids.is_empty() {
        return 0;
    }

    let world_raw = world as *mut acacia_ecs::World;
    let Some(_guard) = world_ptr::enter_world_ptr(world_raw) else {
        tracing::error!(
            "pre_cache_acaciadata: world pointer already active; \
             call this outside any script dispatch window"
        );
        return 0;
    };

    let total = ids.len();
    let mut count = 0;
    for id in ids {
        let bytes = id.uuid().into_bytes();
        let status = unsafe { acacia_data_load_ref(bytes.as_ptr()) };
        if status == StatusCode::Ok {
            count += 1;
        } else {
            // Surface the detail the load path recorded (e.g. "input config parse failed:
            // ..."), which the bare status code otherwise hides.
            let detail = acacia_scripting_core::error_buffer::peek_last_error();
            if detail.is_empty() {
                tracing::debug!("pre_cache_acaciadata: load failed for {id}: {status:?}");
            } else {
                tracing::debug!(
                    "pre_cache_acaciadata: load failed for {id}: {status:?} ({detail})"
                );
            }
        }
    }

    tracing::info!(
        "pre_cache_acaciadata: cached {count}/{total} .acaciadata asset(s){}",
        match label {
            Some(l) => format!(" (label='{l}')"),
            None => String::new(),
        }
    );
    count
}

fn is_acaciadata_entry(entry: &acacia_loader::CatalogEntry) -> bool {
    entry.keys.iter().any(|key| {
        let path = key.split_once('#').map_or(key.as_str(), |(p, _)| p);
        path.ends_with(".acaciadata")
    })
}

/// Cache the staged `<data_dir>/ProjectSettings/*.acaciadata` files into the
/// managed `DataBridge` under their stable `settings://<stem>` asset ids.
///
/// Native settings (input, physics, ...) are applied as world resources by
/// `acacia_app::load_all_settings`, but C#-consumed settings (e.g. the render
/// pipeline asset, read via `ProjectSettings.Get<AcaciaRenderPipelineAsset>()`)
/// otherwise never reach `DataBridge`: they have no native `SettingsProvider`
/// and the CLI does not place them in the asset catalog, so `pre_cache_acaciadata`
/// skips them. Without this step `ProjectSettings.Get<T>()` always returns a
/// default, and the additive renderer merge silently no-ops because the project's
/// configured renderer cannot be resolved.
///
/// Each file is cached under `AssetId::from_stable_name("settings://<stem>")`,
/// the exact id the managed `ProjectSettings.Get<T>()` looks up. Idempotent and
/// best-effort: unreadable or unregistered-type files are logged and skipped; the
/// loop never aborts. Returns the number of files cached. Must run after the
/// managed runtime is initialized (so the `DataDispatcher` is wired) and before
/// any consumer reads project settings (the renderer merge, script attach).
pub fn pre_cache_project_settings(
    world: &mut acacia_ecs::World,
    data_dir: &std::path::Path,
) -> usize {
    let settings_dir = data_dir.join("ProjectSettings");
    let read_dir = match std::fs::read_dir(&settings_dir) {
        Ok(d) => d,
        Err(_) => return 0,
    };

    let mut files: Vec<(String, std::path::PathBuf)> = Vec::new();
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("acaciadata") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if stem.is_empty() {
            continue;
        }
        files.push((stem.to_string(), path));
    }

    if files.is_empty() {
        return 0;
    }

    let world_raw = world as *mut acacia_ecs::World;
    let Some(_guard) = world_ptr::enter_world_ptr(world_raw) else {
        tracing::error!(
            "pre_cache_project_settings: world pointer already active; \
             call this outside any script dispatch window"
        );
        return 0;
    };

    let mut count = 0;
    for (stem, path) in files {
        let toml = match std::fs::read_to_string(&path) {
            Ok(content) => content,
            Err(e) => {
                tracing::warn!(
                    "pre_cache_project_settings: failed to read {}: {e}",
                    path.display()
                );
                continue;
            }
        };

        let asset_id =
            acacia_core::AssetId::from_stable_name(&format!("settings://{stem}")).to_string();
        let status = unsafe {
            acacia_data_load(
                asset_id.as_ptr(),
                asset_id.len() as i32,
                toml.as_ptr(),
                toml.len() as i32,
            )
        };
        if status == StatusCode::Ok {
            count += 1;
        } else {
            // Type not registered as an AcaciaData subclass (e.g. settings only
            // consumed natively) -> not cached in DataBridge, which is fine.
            let detail = acacia_scripting_core::error_buffer::peek_last_error();
            tracing::debug!(
                "pre_cache_project_settings: '{stem}' not cached: {status:?}{}",
                if detail.is_empty() {
                    String::new()
                } else {
                    format!(" ({detail})")
                }
            );
        }
    }

    tracing::info!(
        "pre_cache_project_settings: cached {count} project settings asset(s) into DataBridge"
    );
    count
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

        let toml_string = build_toml_catalog_string(&[group.clone()], &toml_entries);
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
        let mut out = String::new();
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
                "mobs/rat.acaciadata",
                b"type = \"MobStatsData\"\nhp = 25\n".to_vec(),
                vec!["startup"],
            ),
            (
                id_other,
                "sprites/rat.png",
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
                "mobs/rat.acaciadata",
                b"type = \"MobStatsData\"\nhp = 25\n".to_vec(),
                vec!["startup"],
            ),
            (
                id_b,
                "mobs/wolf.acaciadata",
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
            "mobs/rat.acaciadata",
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
        // No ProjectSettings/ subdirectory exists under the temp data dir.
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
        let settings_dir = dir.path().join("ProjectSettings");
        std::fs::create_dir_all(&settings_dir).unwrap();
        std::fs::write(
            settings_dir.join("render_pipeline.acaciadata"),
            "type = \"AcaciaRenderPipelineAsset\"\ndefault_renderer = \"c21532d2-6a12-49a7-9ce7-aa4cbe8c071c\"\n",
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
        assert!(calls[0].1.contains("default_renderer"));
    }
}

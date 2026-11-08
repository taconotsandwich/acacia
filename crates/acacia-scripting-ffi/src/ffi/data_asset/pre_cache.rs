use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr;

use super::{acacia_data_load, acacia_data_load_ref};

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
/// Returns the number of registered managed assets cached, or the first load
/// failure. Native-only `.acaciadata` entries are excluded by their unregistered
/// managed type before loading. A project that declares no `[AcaciaData]` types
/// at all issues no `RegisterDataType` call, so it has no `DataAssetStore`; every
/// entry is then native-only and nothing is cached.
pub fn pre_cache_acaciadata(
    world: &mut acacia_ecs::World,
    label: Option<&str>,
) -> Result<usize, String> {
    // The store is created lazily by the first `RegisterDataType` call, so its
    // absence means the project registered zero managed data-asset types -- not
    // that registration has yet to run: every caller runs managed initialization
    // as a hard gate ahead of this pass. An absent store therefore filters like
    // an empty one, leaving every catalog entry native-only.
    let ids: Vec<acacia_core::AssetId> = {
        let server = world
            .get_resource::<acacia_loader::AssetServer>()
            .ok_or_else(|| "pre_cache_acaciadata requires AssetServer".to_string())?;
        let managed_types =
            world.get_resource::<acacia_scripting_core::data_store::DataAssetStore>();
        server.entry_ids_matching(|entry| {
            is_acaciadata_entry(entry)
                && managed_types
                    .as_deref()
                    .is_some_and(|types| types.registered_type_id(&entry.type_name).is_some())
                && match label {
                    Some(selected) => entry.labels.iter().any(|entry| entry == selected),
                    None => true,
                }
        })
    };

    if ids.is_empty() {
        return Ok(0);
    }

    let total = ids.len();
    let count = world_ptr::enter_world(world, |_| {
        let mut count = 0;
        for id in ids {
            let bytes = id.uuid().into_bytes();
            let status = unsafe { acacia_data_load_ref(bytes.as_ptr()) };
            if status != StatusCode::Ok {
                return Err(data_load_failure(
                    "pre_cache_acaciadata",
                    &id.to_string(),
                    status,
                ));
            }
            count += 1;
        }
        Ok(count)
    })
    .ok_or_else(|| {
        "pre_cache_acaciadata must run outside every script dispatch window".to_string()
    })??;

    tracing::info!(
        "pre_cache_acaciadata: cached {count}/{total} .acaciadata asset(s){}",
        match label {
            Some(l) => format!(" (label='{l}')"),
            None => String::new(),
        }
    );
    Ok(count)
}

fn is_acaciadata_entry(entry: &acacia_loader::CatalogEntry) -> bool {
    entry.keys.iter().any(|key| {
        let path = key.split_once('#').map_or(key.as_str(), |(p, _)| p);
        path.ends_with(".acaciadata")
    })
}

/// Cache staged project and player settings files into the
/// managed `DataBridge` under their stable `settings://<stem>` asset ids.
///
/// Native settings (input, physics, rendering, ...) are applied as world
/// resources by `acacia_app::load_all_settings`; this pass mirrors the same
/// stable settings files into `DataBridge` for C# `ProjectSettings.Get<T>()`.
/// The CLI does not place scoped settings files in the asset catalog, so
/// `pre_cache_acaciadata` skips them. Without this step managed settings reads
/// return defaults, and the additive renderer merge cannot resolve the project's
/// configured renderer.
///
/// Each file is cached under `AssetId::from_stable_name("settings://<stem>")`,
/// the exact id the managed `ProjectSettings.Get<T>()` looks up. Native-only
/// providers are excluded explicitly; malformed, ambiguous, or failed managed
/// settings stop boot. Must run after the
/// managed runtime is initialized (so the `DataDispatcher` is wired) and before
/// any consumer reads project settings (the renderer merge, script attach).
pub fn pre_cache_project_settings(
    world: &mut acacia_ecs::World,
    data_dir: &std::path::Path,
) -> Result<usize, String> {
    let files = acacia_app::scan_settings_dir(data_dir)
        .map_err(|error| format!("failed to scan project settings: {error}"))?;

    let mut key_counts = std::collections::HashMap::new();
    for file in &files {
        *key_counts.entry(file.key.clone()).or_insert(0usize) += 1;
    }
    for (key, count) in &key_counts {
        if *count > 1 {
            return Err(format!(
                "duplicate runtime settings key '{key}' exists in more than one scope"
            ));
        }
    }

    if files.is_empty() {
        return Ok(0);
    }

    let managed_files = {
        let settings_registry = world
            .get_resource::<acacia_app::SettingsRegistry>()
            .ok_or_else(|| "pre_cache_project_settings requires SettingsRegistry".to_string())?;
        let managed_types =
            world.get_resource::<acacia_scripting_core::data_store::DataAssetStore>();
        let mut managed_files = Vec::new();
        for file in files {
            let descriptor = settings_registry.get(&file.key).ok_or_else(|| {
                format!(
                    "project settings '{}' has no registered native provider",
                    file.key
                )
            })?;
            if descriptor.scope != file.scope {
                return Err(format!(
                    "project settings '{}' is in {} scope but its provider requires {} scope",
                    file.key,
                    file.scope.directory_name(),
                    descriptor.scope.directory_name()
                ));
            }
            let payload = std::fs::read(&file.path)
                .map_err(|error| format!("failed to read {}: {error}", file.path.display()))?;
            let type_name = super::extract_type_name(&payload)
                .map_err(|error| format!("failed to inspect {}: {error}", file.path.display()))?;
            let is_managed = managed_types
                .as_deref()
                .and_then(|types| types.registered_type_id(&type_name))
                .is_some();
            if is_managed {
                managed_files.push((file.key, payload));
            }
        }
        managed_files
    };

    if managed_files.is_empty() {
        return Ok(0);
    }

    let count = world_ptr::enter_world(world, |_| {
        let mut count = 0;
        for (key, payload) in managed_files {
            let asset_id =
                acacia_core::AssetId::from_stable_name(&format!("settings://{key}")).to_string();
            let status = unsafe {
                acacia_data_load(
                    asset_id.as_ptr(),
                    asset_id.len() as i32,
                    payload.as_ptr(),
                    payload.len() as i32,
                )
            };
            if status != StatusCode::Ok {
                return Err(data_load_failure(
                    "pre_cache_project_settings",
                    &key,
                    status,
                ));
            }
            count += 1;
        }
        Ok(count)
    })
    .ok_or_else(|| {
        "pre_cache_project_settings must run outside every script dispatch window".to_string()
    })??;

    tracing::info!(
        "pre_cache_project_settings: cached {count} project settings asset(s) into DataBridge"
    );
    Ok(count)
}

fn data_load_failure(operation: &str, identity: &str, status: StatusCode) -> String {
    let detail = acacia_scripting_core::error_buffer::peek_last_error();
    if detail.is_empty() {
        format!("{operation}: load failed for {identity}: {status:?}")
    } else {
        format!("{operation}: load failed for {identity}: {status:?} ({detail})")
    }
}

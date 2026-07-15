use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::StatusCode;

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
/// the exact id the managed `ProjectSettings.Get<T>()` looks up. Idempotent and
/// best-effort: unreadable or unregistered-type files are logged and skipped; the
/// loop never aborts. Returns the number of files cached. Must run after the
/// managed runtime is initialized (so the `DataDispatcher` is wired) and before
/// any consumer reads project settings (the renderer merge, script attach).
pub fn pre_cache_project_settings(
    world: &mut acacia_ecs::World,
    data_dir: &std::path::Path,
) -> usize {
    let mut files = acacia_app::scan_settings_dir(data_dir);
    if let Some(registry) = world.get_resource::<acacia_app::SettingsRegistry>() {
        files.retain(|file| match registry.get(&file.key) {
            Some(descriptor) if descriptor.scope != file.scope => {
                tracing::warn!(
                    "pre_cache_project_settings: ignoring '{}' from {} scope; expected {} scope",
                    file.key,
                    file.scope.directory_name(),
                    descriptor.scope.directory_name()
                );
                false
            }
            _ => true,
        });
    }

    let mut key_counts = std::collections::HashMap::new();
    for file in &files {
        *key_counts.entry(file.key.clone()).or_insert(0usize) += 1;
    }
    for (key, count) in &key_counts {
        if *count > 1 {
            tracing::warn!(
                "pre_cache_project_settings: ignoring duplicate runtime settings key '{key}'"
            );
        }
    }
    files.retain(|file| key_counts.get(&file.key) == Some(&1));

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
    for file in files {
        let toml = match std::fs::read_to_string(&file.path) {
            Ok(content) => content,
            Err(e) => {
                tracing::warn!(
                    "pre_cache_project_settings: failed to read {}: {e}",
                    file.path.display()
                );
                continue;
            }
        };

        let asset_id =
            acacia_core::AssetId::from_stable_name(&format!("settings://{}", file.key)).to_string();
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
                "pre_cache_project_settings: '{}' not cached: {status:?}{}",
                file.key,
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

use std::fmt;
use std::path::PathBuf;

use acacia_app::settings::{
    RustProjectSettingsClaim, SETTINGS_TABLE_ORDER_KEY, SETTINGS_TYPE_KEY, SettingsEntry, SettingsScope,
    take_script_settings_type, take_settings_type,
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr;

use super::bridge::{load_by_id, load_payload};

/// Failure returned by [`pre_cache_acaciadata`], [`pre_cache_project_settings`],
/// [`pre_cache_settings_tables`], and [`pre_cache_settings_entries`].
#[derive(Debug, thiserror::Error)]
pub enum DataPreCacheError {
    MissingAssetServer,
    MissingSettingsRegistry,
    InsideDispatchWindow {
        operation: &'static str,
    },
    ScanSettings(#[source] acacia_app::SettingsScanError),
    DuplicateSettingsKey {
        key: String,
    },
    MissingSettingsProvider {
        key: String,
        path: PathBuf,
    },
    ScopeMismatch {
        key: String,
        actual: &'static str,
        expected: &'static str,
    },
    EncodeSettings {
        path: PathBuf,
        source: acacia_binary::BinaryError,
    },
    InvalidSettingsType {
        path: PathBuf,
        source: acacia_app::SettingsError,
    },
    LoadFailed {
        operation: &'static str,
        identity: String,
        status: StatusCode,
        detail: String,
    },
}

impl fmt::Display for DataPreCacheError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingAssetServer => f.write_str("pre_cache_acaciadata requires AssetServer"),
            Self::MissingSettingsRegistry => f.write_str("pre_cache_project_settings requires SettingsRegistry"),
            Self::InsideDispatchWindow { operation } => {
                write!(f, "{operation} must run outside every script dispatch window")
            }
            Self::ScanSettings(error) => write!(f, "failed to scan project settings: {error}"),
            Self::DuplicateSettingsKey { key } => {
                write!(
                    f,
                    "duplicate runtime settings key '{key}' exists in more than one scope"
                )
            }
            Self::MissingSettingsProvider { key, path } => {
                write!(
                    f,
                    "Cannot load settings '{key}' from '{}': no engine package and no script type reads it",
                    path.display()
                )
            }
            Self::ScopeMismatch { key, actual, expected } => write!(
                f,
                "project settings '{key}' is in {actual} scope but its provider requires {expected} scope"
            ),
            Self::EncodeSettings { path, source } => write!(f, "failed to encode {}: {source}", path.display()),
            Self::InvalidSettingsType { path, source } => write!(f, "failed to read {}: {source}", path.display()),
            Self::LoadFailed {
                operation,
                identity,
                status,
                detail,
            } => {
                if detail.is_empty() {
                    write!(f, "{operation}: load failed for {identity}: {status:?}")
                } else {
                    write!(f, "{operation}: load failed for {identity}: {status:?} ({detail})")
                }
            }
        }
    }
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
/// Native-only `.acaciadata` entries are excluded by their unregistered managed
/// type before loading. A project that declares no `[AcaciaData]` types at all
/// issues no `RegisterDataType` call, so it has no `DataAssetStore`; every entry
/// is then native-only and nothing is cached.
///
/// One file that fails to load does not stop the game: it is reported as an
/// error, skipped, and named in the returned [`DataPreCache`], and the rest are
/// still cached. Only a pass that cannot run at all returns an error.
pub fn pre_cache_acaciadata(
    world: &mut acacia_ecs::World,
    label: Option<&str>,
) -> Result<DataPreCache, DataPreCacheError> {
    // The store is created lazily by the first `RegisterDataType` call, so its
    // absence means the project registered zero managed data-asset types -- not
    // that registration has yet to run: every caller runs managed initialization
    // as a hard gate ahead of this pass. An absent store therefore filters like
    // an empty one, leaving every catalog entry native-only.
    let assets: Vec<(acacia_core::AssetId, String)> = {
        let server = world
            .get_resource::<acacia_loader::AssetServer>()
            .ok_or(DataPreCacheError::MissingAssetServer)?;
        let managed_types = world.get_resource::<acacia_scripting_core::data_store::DataAssetStore>();
        server
            .entry_ids_matching(|entry| {
                is_acaciadata_entry(entry)
                    && managed_types
                        .as_deref()
                        .is_some_and(|types| types.registered_type_id(&entry.type_name).is_some())
                    && match label {
                        Some(selected) => entry.labels.iter().any(|entry| entry == selected),
                        None => true,
                    }
            })
            .into_iter()
            .map(|id| (id, server.id_to_path(id).unwrap_or_else(|| id.to_string())))
            .collect()
    };

    if assets.is_empty() {
        return Ok(DataPreCache::default());
    }

    let total = assets.len();
    let report = world_ptr::enter_world(world, |_| {
        let mut report = DataPreCache::default();
        for (id, path) in assets {
            let status = load_by_id(id);
            if status == StatusCode::Ok {
                report.cached += 1;
                continue;
            }
            let failure = data_load_failure("pre_cache_acaciadata", &path, status).to_string();
            tracing::error!("{failure}; the asset was skipped");
            report.skipped.push(failure);
        }
        report
    })
    .ok_or(DataPreCacheError::InsideDispatchWindow {
        operation: "pre_cache_acaciadata",
    })?;

    tracing::info!(
        "pre_cache_acaciadata: cached {}/{total} .acaciadata asset(s){}",
        report.cached,
        match label {
            Some(l) => format!(" (label='{l}')"),
            None => String::new(),
        }
    );
    Ok(report)
}

/// What [`pre_cache_acaciadata`] cached and what it skipped.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DataPreCache {
    /// Assets now cached in the managed `DataBridge`.
    pub cached: usize,
    /// One message per asset that failed to load, naming its file and why.
    pub skipped: Vec<String>,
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
/// the exact id the managed `ProjectSettings.Get<T>()` looks up. Settings no C#
/// class reads are left out; malformed, ambiguous, or failed managed settings
/// stop boot. Must run after the
/// managed runtime is initialized (so the `DataDispatcher` is wired) and before
/// any consumer reads project settings (the renderer merge, script attach).
pub fn pre_cache_project_settings(
    world: &mut acacia_ecs::World,
    data_dir: &std::path::Path,
) -> Result<usize, DataPreCacheError> {
    pre_cache_project_settings_with_native_claims(world, data_dir, &[])
}

/// Like [`pre_cache_project_settings`], recognizing Rust `#[project_settings]`
/// claims in `native_claims` alongside engine providers and C# claims.
pub fn pre_cache_project_settings_with_native_claims(
    world: &mut acacia_ecs::World,
    data_dir: &std::path::Path,
    native_claims: &[RustProjectSettingsClaim<'_>],
) -> Result<usize, DataPreCacheError> {
    let files = acacia_app::scan_settings_dir(data_dir).map_err(DataPreCacheError::ScanSettings)?;
    pre_cache_settings_tables_with_native_claims(world, &files, native_claims)
}

/// Mirror the same decoded settings tables that the host applied natively.
/// The provider or claiming C# type of each file names its C# class, so a file
/// may leave its `type` out here as it may for the native reader. Run after
/// managed registration and before attaching any managed script.
pub fn pre_cache_settings_tables(
    world: &mut acacia_ecs::World,
    files: &[acacia_app::settings::SettingsFile],
) -> Result<usize, DataPreCacheError> {
    pre_cache_settings_tables_with_native_claims(world, files, &[])
}

/// Like [`pre_cache_settings_tables`], recognizing Rust `#[project_settings]`
/// claims in `native_claims` alongside engine providers and C# claims.
pub fn pre_cache_settings_tables_with_native_claims(
    world: &mut acacia_ecs::World,
    files: &[acacia_app::settings::SettingsFile],
    native_claims: &[RustProjectSettingsClaim<'_>],
) -> Result<usize, DataPreCacheError> {
    let entries: Vec<SettingsEntry> = files
        .iter()
        .map(|file| SettingsEntry {
            scope: file.scope,
            key: file.key.clone(),
            source: file.path.display().to_string(),
            table: file.data.clone(),
        })
        .collect();
    pre_cache_settings_entries(world, &entries, native_claims)
}

/// Mirror decoded settings entries (with display source paths, including web
/// boot data without filesystem paths) into the managed `DataBridge`.
pub fn pre_cache_settings_entries(
    world: &mut acacia_ecs::World,
    entries: &[SettingsEntry],
    native_claims: &[RustProjectSettingsClaim<'_>],
) -> Result<usize, DataPreCacheError> {
    let mut key_counts = std::collections::HashMap::new();
    for entry in entries {
        *key_counts.entry(entry.key.clone()).or_insert(0usize) += 1;
    }
    for (key, count) in &key_counts {
        if *count > 1 {
            return Err(DataPreCacheError::DuplicateSettingsKey { key: key.clone() });
        }
    }

    if entries.is_empty() {
        return Ok(0);
    }

    let managed_files = {
        let settings_registry = world
            .get_resource::<acacia_app::SettingsRegistry>()
            .ok_or(DataPreCacheError::MissingSettingsRegistry)?;
        let managed_types = world.get_resource::<acacia_scripting_core::data_store::DataAssetStore>();
        let mut managed_files = Vec::new();
        for entry in entries {
            let path = PathBuf::from(&entry.source);
            let mut table = entry.table.clone();
            let cs_type_name = if let Some(descriptor) = settings_registry.get(&entry.key) {
                if descriptor.scope != entry.scope {
                    return Err(DataPreCacheError::ScopeMismatch {
                        key: entry.key.clone(),
                        actual: entry.scope.directory_name(),
                        expected: descriptor.scope.directory_name(),
                    });
                }
                take_settings_type(&mut table, descriptor.type_name).map_err(|source| {
                    DataPreCacheError::InvalidSettingsType {
                        path: path.clone(),
                        source,
                    }
                })?;
                descriptor.type_name.map(str::to_owned)
            } else {
                let cs_claim = managed_types
                    .as_deref()
                    .and_then(|types| types.project_settings_type(&entry.key));
                let rust_claim = native_claims.iter().find(|claim| claim.key == entry.key);
                if cs_claim.is_none() && rust_claim.is_none() {
                    return Err(DataPreCacheError::MissingSettingsProvider {
                        key: entry.key.clone(),
                        path,
                    });
                }
                if entry.scope != SettingsScope::Project {
                    return Err(DataPreCacheError::ScopeMismatch {
                        key: entry.key.clone(),
                        actual: entry.scope.directory_name(),
                        expected: SettingsScope::Project.directory_name(),
                    });
                }
                let mut allowed = Vec::with_capacity(3);
                if let Some(cs_type) = cs_claim {
                    allowed.push(cs_type);
                }
                if let Some(rust) = rust_claim {
                    allowed.push(rust.header);
                    if rust.type_name != rust.header {
                        allowed.push(rust.type_name);
                    }
                }
                take_script_settings_type(&mut table, &allowed).map_err(|source| {
                    DataPreCacheError::InvalidSettingsType {
                        path: path.clone(),
                        source,
                    }
                })?;
                cs_claim.map(str::to_owned)
            };

            let Some(type_name) = cs_type_name.filter(|name| {
                managed_types
                    .as_deref()
                    .is_some_and(|types| types.registered_type_id(name).is_some())
            }) else {
                continue;
            };
            table.remove(SETTINGS_TABLE_ORDER_KEY);
            table.insert(SETTINGS_TYPE_KEY.into(), acacia_binary::Value::String(type_name));
            let payload = acacia_binary::binary_value::encode_table(&table).map_err(|source| {
                DataPreCacheError::EncodeSettings {
                    path: path.clone(),
                    source,
                }
            })?;
            managed_files.push((entry.key.clone(), entry.source.clone(), payload));
        }
        managed_files
    };

    if managed_files.is_empty() {
        return Ok(0);
    }

    let count = world_ptr::enter_world(world, |_| {
        let mut count = 0;
        for (key, source, payload) in managed_files {
            let asset_id = acacia_core::AssetId::from_stable_name(&format!("settings://{key}")).to_string();
            let status = load_payload(&asset_id, &payload);
            if status != StatusCode::Ok {
                return Err(data_settings_load_failure(&key, &source, status));
            }
            count += 1;
        }
        Ok(count)
    })
    .ok_or(DataPreCacheError::InsideDispatchWindow {
        operation: "pre_cache_project_settings",
    })??;

    tracing::info!("pre_cache_project_settings: cached {count} project settings asset(s) into DataBridge");
    Ok(count)
}

fn data_settings_load_failure(key: &str, source: &str, status: StatusCode) -> DataPreCacheError {
    let raw_detail = acacia_scripting_core::error_buffer::peek_last_error();
    let detail = if raw_detail.is_empty() {
        source.to_owned()
    } else if source.is_empty() {
        raw_detail
    } else {
        format!("{source}: {raw_detail}")
    };
    DataPreCacheError::LoadFailed {
        operation: "pre_cache_project_settings",
        identity: key.to_owned(),
        status,
        detail,
    }
}

fn data_load_failure(operation: &'static str, identity: &str, status: StatusCode) -> DataPreCacheError {
    let detail = acacia_scripting_core::error_buffer::peek_last_error();
    DataPreCacheError::LoadFailed {
        operation,
        identity: identity.to_owned(),
        status,
        detail,
    }
}

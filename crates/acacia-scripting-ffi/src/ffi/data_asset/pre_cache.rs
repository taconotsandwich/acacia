use std::fmt;
use std::path::PathBuf;

use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr;

use super::bridge::{load_by_id, load_payload};
use super::envelope::BinaryTableError;

/// Failure returned by [`pre_cache_acaciadata`], [`pre_cache_project_settings`],
/// and [`pre_cache_settings_tables`].
#[derive(Debug)]
pub enum DataPreCacheError {
    MissingAssetServer,
    MissingSettingsRegistry,
    InsideDispatchWindow {
        operation: &'static str,
    },
    ScanSettings(acacia_app::SettingsScanError),
    DuplicateSettingsKey {
        key: String,
    },
    MissingSettingsProvider {
        key: String,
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
    InspectSettings {
        path: PathBuf,
        source: BinaryTableError,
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
            Self::MissingSettingsProvider { key } => {
                write!(f, "project settings '{key}' has no registered native provider")
            }
            Self::ScopeMismatch { key, actual, expected } => write!(
                f,
                "project settings '{key}' is in {actual} scope but its provider requires {expected} scope"
            ),
            Self::EncodeSettings { path, source } => write!(f, "failed to encode {}: {source}", path.display()),
            Self::InspectSettings { path, source } => write!(f, "failed to inspect {}: {source}", path.display()),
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

impl std::error::Error for DataPreCacheError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::ScanSettings(error) => Some(error),
            Self::EncodeSettings { source, .. } => Some(source),
            Self::InspectSettings { source, .. } => Some(source),
            Self::MissingAssetServer
            | Self::MissingSettingsRegistry
            | Self::InsideDispatchWindow { .. }
            | Self::DuplicateSettingsKey { .. }
            | Self::MissingSettingsProvider { .. }
            | Self::ScopeMismatch { .. }
            | Self::LoadFailed { .. } => None,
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
/// the exact id the managed `ProjectSettings.Get<T>()` looks up. Native-only
/// providers are excluded explicitly; malformed, ambiguous, or failed managed
/// settings stop boot. Must run after the
/// managed runtime is initialized (so the `DataDispatcher` is wired) and before
/// any consumer reads project settings (the renderer merge, script attach).
pub fn pre_cache_project_settings(
    world: &mut acacia_ecs::World,
    data_dir: &std::path::Path,
) -> Result<usize, DataPreCacheError> {
    let files = acacia_app::scan_settings_dir(data_dir).map_err(DataPreCacheError::ScanSettings)?;
    pre_cache_settings_tables(world, &files)
}

/// Mirror the same decoded settings tables that the host applied natively.
/// Run after managed registration and before attaching any managed script.
pub fn pre_cache_settings_tables(
    world: &mut acacia_ecs::World,
    files: &[acacia_app::settings::SettingsFile],
) -> Result<usize, DataPreCacheError> {
    let mut key_counts = std::collections::HashMap::new();
    for file in files {
        *key_counts.entry(file.key.clone()).or_insert(0usize) += 1;
    }
    for (key, count) in &key_counts {
        if *count > 1 {
            return Err(DataPreCacheError::DuplicateSettingsKey { key: key.clone() });
        }
    }

    if files.is_empty() {
        return Ok(0);
    }

    let managed_files = {
        let settings_registry = world
            .get_resource::<acacia_app::SettingsRegistry>()
            .ok_or(DataPreCacheError::MissingSettingsRegistry)?;
        let managed_types = world.get_resource::<acacia_scripting_core::data_store::DataAssetStore>();
        let mut managed_files = Vec::new();
        for file in files {
            let descriptor = settings_registry
                .get(&file.key)
                .ok_or_else(|| DataPreCacheError::MissingSettingsProvider { key: file.key.clone() })?;
            if descriptor.scope != file.scope {
                return Err(DataPreCacheError::ScopeMismatch {
                    key: file.key.clone(),
                    actual: file.scope.directory_name(),
                    expected: descriptor.scope.directory_name(),
                });
            }
            let payload = acacia_binary::binary_value::encode_table(&file.data).map_err(|source| {
                DataPreCacheError::EncodeSettings {
                    path: file.path.clone(),
                    source,
                }
            })?;
            let type_name =
                super::extract_type_name(&payload).map_err(|source| DataPreCacheError::InspectSettings {
                    path: file.path.clone(),
                    source,
                })?;
            let is_managed = managed_types
                .as_deref()
                .and_then(|types| types.registered_type_id(&type_name))
                .is_some();
            if is_managed {
                managed_files.push((file.key.clone(), payload));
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
            let asset_id = acacia_core::AssetId::from_stable_name(&format!("settings://{key}")).to_string();
            let status = load_payload(&asset_id, &payload);
            if status != StatusCode::Ok {
                return Err(data_load_failure("pre_cache_project_settings", &key, status));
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

fn data_load_failure(operation: &'static str, identity: &str, status: StatusCode) -> DataPreCacheError {
    let detail = acacia_scripting_core::error_buffer::peek_last_error();
    DataPreCacheError::LoadFailed {
        operation,
        identity: identity.to_owned(),
        status,
        detail,
    }
}

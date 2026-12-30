use alloc::{
    collections::BTreeMap,
    format,
    string::{String, ToString},
    vec::Vec,
};
#[cfg(feature = "std")]
use std::path::Path;

use super::files::SettingsScope;
#[cfg(feature = "std")]
use super::files::{SettingsFile, SettingsScan, scan_settings_dir_report};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use super::files::{is_authoring_only_settings, scan_authored_settings_dir_report};
use super::{
    ProjectSettingsTables, SETTINGS_TABLE_ORDER_KEY, SettingsRegistry, encode_settings_table, settings_asset_id,
    take_script_settings_type,
};
use acacia_binary::Table;
use acacia_core::AssetId;
use acacia_ecs::Resource;

/// Policy for `settings/project/<key>.acaciadata` files whose key no registered
/// engine [`SettingsProvider`](super::SettingsProvider) owns.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnownedProjectSettings {
    /// Fail immediately (default for callers without a script registration pass).
    Reject,
    /// Stage into [`PendingProjectSettings`] until scripts register their claims.
    Defer,
    /// Leave out without error (for script-less previews such as offscreen render).
    Skip,
}

/// One decoded settings table paired with its scope, key, and display source
/// path so validation and unclaimed-key diagnostics can name the file.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingsEntry {
    pub scope: SettingsScope,
    pub key: String,
    pub source: String,
    pub table: Table,
}

/// One `settings/project/<key>.acaciadata` file deferred until scripts register
/// their `[ProjectSettings]` / `#[project_settings]` claims.
#[derive(Clone, Debug)]
pub struct PendingProjectSetting {
    pub key: String,
    pub source: String,
    pub table: Table,
}

/// Project-scope settings files whose keys had no registered engine provider
/// when initial settings loaded.
#[derive(Clone, Debug, Default)]
pub struct PendingProjectSettings {
    entries: Vec<PendingProjectSetting>,
}

impl Resource for PendingProjectSettings {}

impl PendingProjectSettings {
    pub fn new(entries: Vec<PendingProjectSetting>) -> Self {
        Self { entries }
    }

    pub fn entries(&self) -> &[PendingProjectSetting] {
        &self.entries
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// One Rust `#[project_settings("key")]` claim passed to
/// [`finalize_project_settings`].
#[derive(Clone, Copy)]
pub struct RustProjectSettingsClaim<'a> {
    pub key: &'a str,
    /// Canonical Rust type name (e.g. `my_crate::CombatSettings`).
    pub type_name: &'a str,
    /// Short header name (e.g. `CombatSettings`).
    pub header: &'a str,
    /// Strict field validator over the decoded table (without `type` or order metadata).
    pub validate: fn(&Table) -> Result<(), String>,
}

/// Script-side project settings claims collected once C# and/or Rust scripts
/// have registered.
#[derive(Default)]
pub struct ProjectSettingsClaims<'a> {
    /// `(key, csharp_type_name)` claims from managed `[ProjectSettings]` classes.
    pub managed: Vec<(&'a str, &'a str)>,
    /// Claims from linked Rust `#[project_settings]` structs.
    pub native: Vec<RustProjectSettingsClaim<'a>>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SettingsLoadReport {
    errors: Vec<String>,
}

impl SettingsLoadReport {
    pub fn errors(&self) -> &[String] {
        &self.errors
    }

    pub fn is_success(&self) -> bool {
        self.errors.is_empty()
    }

    pub fn summary(&self) -> String {
        self.errors.join("; ")
    }

    fn log_errors(&self) {
        for error in &self.errors {
            tracing::warn!("{error}");
        }
    }
}

/// Load all settings files from a project directory and apply them to the world
/// using the registered settings providers.
#[cfg(feature = "std")]
pub fn load_all_settings(world: &mut acacia_ecs::World, project_path: &Path) -> SettingsLoadReport {
    load_all_settings_with_policy(world, project_path, UnownedProjectSettings::Reject)
}

/// Load all settings files from a project directory with explicit handling for
/// project-scope files whose key no registered engine provider owns.
#[cfg(feature = "std")]
pub fn load_all_settings_with_policy(
    world: &mut acacia_ecs::World,
    project_path: &Path,
    unowned: UnownedProjectSettings,
) -> SettingsLoadReport {
    let scan = scan_settings_dir_report(project_path);
    load_scanned_settings(world, scan, unowned).err().unwrap_or_default()
}

/// Load the authored settings of the project at `project_path` into a game's
/// world, as a built game loads the ones its build staged: every file of a
/// runtime scope whose key the game `reads`, each by the provider of its
/// scope. Files only authoring tools read ([`is_authoring_only_settings`])
/// are left out without asking. Returns the files it applied, or, when it
/// applied none, why.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn load_authored_runtime_settings(
    world: &mut acacia_ecs::World,
    project_path: &Path,
    reads: impl Fn(&str) -> bool,
) -> Result<Vec<SettingsFile>, SettingsLoadReport> {
    load_authored_runtime_settings_with_policy(world, project_path, reads, UnownedProjectSettings::Reject)
}

/// Like [`load_authored_runtime_settings`], with explicit handling for
/// project-scope files whose key no registered engine provider owns.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn load_authored_runtime_settings_with_policy(
    world: &mut acacia_ecs::World,
    project_path: &Path,
    reads: impl Fn(&str) -> bool,
    unowned: UnownedProjectSettings,
) -> Result<Vec<SettingsFile>, SettingsLoadReport> {
    let mut scan = scan_authored_settings_dir_report(project_path);
    scan.files
        .retain(|file| !is_authoring_only_settings(file.scope, &file.key) && reads(&file.key));
    load_scanned_settings(world, scan, unowned)
}

#[cfg(feature = "std")]
fn load_scanned_settings(
    world: &mut acacia_ecs::World,
    scan: SettingsScan,
    unowned: UnownedProjectSettings,
) -> Result<Vec<SettingsFile>, SettingsLoadReport> {
    let report = if scan.errors.is_empty() {
        load_matching_settings_tables(
            world,
            scan.files.iter().map(|file| {
                (
                    Some(file.scope),
                    file.key.clone(),
                    Some(file.path.display().to_string()),
                    file.data.clone(),
                )
            }),
            unowned,
        )
    } else {
        SettingsLoadReport { errors: scan.errors }
    };
    report.log_errors();
    if report.is_success() {
        Ok(scan.files)
    } else {
        Err(report)
    }
}

/// Load parsed settings tables and apply them to the world using the
/// registered settings providers.
pub fn load_settings_tables(
    world: &mut acacia_ecs::World,
    files: impl IntoIterator<Item = (String, Table)>,
) -> SettingsLoadReport {
    let report = load_matching_settings_tables(
        world,
        files.into_iter().map(|(key, table)| (None, key, None, table)),
        UnownedProjectSettings::Reject,
    );
    report.log_errors();
    report
}

/// Load parsed settings tables only when their physical scope matches the
/// registered provider.
pub fn load_scoped_settings_tables(
    world: &mut acacia_ecs::World,
    files: impl IntoIterator<Item = (SettingsScope, String, Table)>,
) -> SettingsLoadReport {
    let report = load_matching_settings_tables(
        world,
        files
            .into_iter()
            .map(|(scope, key, table)| (Some(scope), key, None, table)),
        UnownedProjectSettings::Reject,
    );
    report.log_errors();
    report
}

/// Load parsed settings entries carrying their source paths, with explicit
/// handling for project-scope files whose key no registered engine provider
/// owns.
pub fn load_scoped_settings_entries(
    world: &mut acacia_ecs::World,
    entries: impl IntoIterator<Item = SettingsEntry>,
    unowned: UnownedProjectSettings,
) -> SettingsLoadReport {
    let report = load_matching_settings_tables(
        world,
        entries
            .into_iter()
            .map(|entry| (Some(entry.scope), entry.key, Some(entry.source), entry.table)),
        unowned,
    );
    report.log_errors();
    report
}

fn load_matching_settings_tables(
    world: &mut acacia_ecs::World,
    files: impl IntoIterator<Item = (Option<SettingsScope>, String, Option<String>, Table)>,
    unowned: UnownedProjectSettings,
) -> SettingsLoadReport {
    let files = files.into_iter().collect::<Vec<_>>();
    let Some(registry) = world.get_resource::<SettingsRegistry>() else {
        if files.is_empty() {
            return SettingsLoadReport::default();
        }
        return SettingsLoadReport {
            errors: files
                .into_iter()
                .map(|(scope, key, _, _)| {
                    let scope = scope.map(SettingsScope::directory_name).unwrap_or("unspecified");
                    format!("Cannot load settings '{key}' from scope '{scope}': no SettingsRegistry is installed")
                })
                .collect(),
        };
    };

    let mut to_load = Vec::with_capacity(files.len());
    let mut deferred = Vec::new();
    let mut seen_keys: BTreeMap<String, usize> = BTreeMap::new();
    let mut errors = Vec::new();
    for (scope, key, source, table) in files {
        if key.trim_ascii().is_empty() {
            errors.push("Cannot load settings with an empty key".to_string());
            continue;
        }
        *seen_keys.entry(key.clone()).or_insert(0) += 1;
        let Some(descriptor) = registry.get(&key) else {
            if scope == Some(SettingsScope::Project) {
                match unowned {
                    UnownedProjectSettings::Defer => {
                        let source = source.unwrap_or_else(|| format!("settings/project/{key}.acaciadata"));
                        deferred.push(PendingProjectSetting { key, source, table });
                        continue;
                    }
                    UnownedProjectSettings::Skip => continue,
                    UnownedProjectSettings::Reject => {}
                }
            }
            errors.push(format!(
                "Cannot load settings '{key}': no registered settings provider owns that key"
            ));
            continue;
        };
        if let Some(scope) = scope
            && descriptor.scope != scope
        {
            errors.push(format!(
                "Cannot load settings '{key}' from scope '{}': its provider requires scope '{}'",
                scope.directory_name(),
                descriptor.scope.directory_name()
            ));
            continue;
        }
        to_load.push((descriptor.prepare_fn, key, source, table));
    }
    drop(registry);
    for (key, count) in seen_keys {
        if count > 1 {
            errors.push(format!(
                "Cannot load settings '{key}': duplicate settings key exists in more than one scope"
            ));
        }
    }
    if !errors.is_empty() {
        return SettingsLoadReport { errors };
    }

    let mut prepared = Vec::with_capacity(to_load.len());
    let mut encoded = Vec::with_capacity(to_load.len());
    for (prepare, key, source, table) in to_load {
        match prepare(world, &table) {
            Ok(apply) => match encode_settings_table(&table) {
                Ok(bytes) => {
                    prepared.push(apply);
                    encoded.push((AssetId::from_stable_name(&settings_asset_id(&key)), bytes));
                }
                Err(error) => errors.push(format_settings_error("encode", &key, source.as_deref(), &error)),
            },
            Err(error) => errors.push(format_settings_error("load", &key, source.as_deref(), &error)),
        }
    }
    if !errors.is_empty() {
        return SettingsLoadReport { errors };
    }

    for apply in prepared {
        apply(world);
    }
    if !encoded.is_empty() {
        if world.get_resource::<ProjectSettingsTables>().is_none() {
            world.insert_resource(ProjectSettingsTables::new());
        }
        let mut tables = world.resource_mut::<ProjectSettingsTables>();
        for (id, bytes) in encoded {
            tables.insert_bytes(id, bytes);
        }
    }
    if unowned == UnownedProjectSettings::Defer {
        world.insert_resource(PendingProjectSettings::new(deferred));
    }

    SettingsLoadReport { errors }
}

/// Validate script-side project settings claims (duplicate keys within either
/// language and mismatched C# claims on engine provider keys) without mutating
/// the world.
pub fn validate_project_settings_claims(
    world: &acacia_ecs::World,
    claims: &ProjectSettingsClaims<'_>,
) -> SettingsLoadReport {
    let report = match index_claims(world, claims) {
        Ok(_) => SettingsLoadReport::default(),
        Err(errors) => SettingsLoadReport { errors },
    };
    report.log_errors();
    report
}

/// Validate all script claims and resolve every deferred project settings file
/// in [`PendingProjectSettings`].
///
/// Each deferred file must be claimed by a C# `[ProjectSettings]` type, a Rust
/// `#[project_settings]` type, or both; unclaimed files fail naming the file
/// and key. An optional `type` header must name one of the claiming types, and
/// every Rust-claimed file is validated strictly before staging into
/// [`ProjectSettingsTables`]. [`PendingProjectSettings`] stays in the world so
/// a later script reload can re-validate against the reloaded claims.
pub fn finalize_project_settings(
    world: &mut acacia_ecs::World,
    claims: &ProjectSettingsClaims<'_>,
) -> SettingsLoadReport {
    let (managed_by_key, native_by_key) = match index_claims(world, claims) {
        Ok(indexed) => indexed,
        Err(errors) => {
            let report = SettingsLoadReport { errors };
            report.log_errors();
            return report;
        }
    };

    let pending = world
        .get_resource::<PendingProjectSettings>()
        .map(|pending| pending.clone())
        .unwrap_or_default();
    if pending.is_empty() {
        return SettingsLoadReport::default();
    }

    let mut errors = Vec::new();
    let mut encoded = Vec::with_capacity(pending.entries().len());
    for entry in pending.entries() {
        let managed = managed_by_key.get(entry.key.as_str()).copied();
        let native = native_by_key.get(entry.key.as_str()).copied();
        if managed.is_none() && native.is_none() {
            errors.push(format!(
                "Cannot load settings '{}' from '{}': no engine package and no script type reads it",
                entry.key, entry.source
            ));
            continue;
        }

        let mut allowed_types = Vec::with_capacity(3);
        if let Some(cs_type) = managed {
            allowed_types.push(cs_type);
        }
        if let Some(rust) = native {
            allowed_types.push(rust.header);
            if rust.type_name != rust.header {
                allowed_types.push(rust.type_name);
            }
        }

        let mut fields = entry.table.clone();
        if let Err(error) = take_script_settings_type(&mut fields, &allowed_types) {
            errors.push(format!(
                "Failed to load settings '{}' from '{}': {error}",
                entry.key, entry.source
            ));
            continue;
        }
        fields.remove(SETTINGS_TABLE_ORDER_KEY);

        if let Some(rust) = native
            && let Err(error) = (rust.validate)(&fields)
        {
            errors.push(format!(
                "Failed to load settings '{}' from '{}': {error}",
                entry.key, entry.source
            ));
            continue;
        }

        match acacia_binary::binary_value::encode_table(&fields) {
            Ok(bytes) => encoded.push((AssetId::from_stable_name(&settings_asset_id(&entry.key)), bytes)),
            Err(error) => errors.push(format!(
                "Failed to encode settings '{}' from '{}': {error}",
                entry.key, entry.source
            )),
        }
    }

    if !errors.is_empty() {
        let report = SettingsLoadReport { errors };
        report.log_errors();
        return report;
    }

    if world.get_resource::<ProjectSettingsTables>().is_none() {
        world.insert_resource(ProjectSettingsTables::new());
    }
    let mut tables = world.resource_mut::<ProjectSettingsTables>();
    for (id, bytes) in encoded {
        tables.insert_bytes(id, bytes);
    }

    SettingsLoadReport::default()
}

type IndexedClaims<'a> = (
    BTreeMap<&'a str, &'a str>,
    BTreeMap<&'a str, RustProjectSettingsClaim<'a>>,
);

fn index_claims<'a>(
    world: &acacia_ecs::World,
    claims: &ProjectSettingsClaims<'a>,
) -> Result<IndexedClaims<'a>, Vec<String>> {
    let mut errors = Vec::new();
    let mut managed_by_key: BTreeMap<&'a str, &'a str> = BTreeMap::new();
    for &(key, type_name) in &claims.managed {
        if let Some(&existing) = managed_by_key.get(key) {
            if existing != type_name {
                errors.push(format!(
                    "Project settings key '{key}' is claimed by multiple C# types: '{existing}' and '{type_name}'"
                ));
            }
        } else {
            managed_by_key.insert(key, type_name);
        }
    }

    let mut native_by_key: BTreeMap<&'a str, RustProjectSettingsClaim<'a>> = BTreeMap::new();
    for &claim in &claims.native {
        if let Some(&existing) = native_by_key.get(claim.key) {
            errors.push(format!(
                "Project settings key '{}' is claimed by multiple Rust types: '{}' and '{}'",
                claim.key, existing.type_name, claim.type_name
            ));
        } else {
            native_by_key.insert(claim.key, claim);
        }
    }

    if let Some(registry) = world.get_resource::<SettingsRegistry>() {
        for (&key, &type_name) in &managed_by_key {
            let Some(descriptor) = registry.get(key) else {
                continue;
            };
            match descriptor.type_name {
                Some(expected) if expected == type_name => {}
                Some(expected) => errors.push(format!(
                    "Project settings key '{key}' is owned by engine class '{expected}' and cannot \
                     also be claimed by C# type '{type_name}'"
                )),
                None => errors.push(format!(
                    "Project settings key '{key}' is owned by an engine provider with no C# class \
                     and cannot be claimed by C# type '{type_name}'"
                )),
            }
        }
    }

    if errors.is_empty() {
        Ok((managed_by_key, native_by_key))
    } else {
        Err(errors)
    }
}

fn format_settings_error(action: &str, key: &str, source: Option<&str>, error: &impl core::fmt::Display) -> String {
    match source {
        Some(source) => format!("Failed to {action} settings '{key}' from '{source}': {error}"),
        None => format!("Failed to {action} settings '{key}': {error}"),
    }
}

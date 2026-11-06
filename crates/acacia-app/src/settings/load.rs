use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
#[cfg(feature = "std")]
use std::path::Path;

use super::SettingsRegistry;
use super::files::SettingsScope;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use super::files::scan_authored_settings_dir_report;
#[cfg(feature = "std")]
use super::files::scan_settings_dir_report;
use acacia_binary::Table;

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

    #[cfg(feature = "std")]
    fn extend(&mut self, other: Self) {
        self.errors.extend(other.errors);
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
    let scan = scan_settings_dir_report(project_path);
    load_scanned_settings(world, scan)
}

/// Load authored project settings for editor play and inspection.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn load_all_authored_settings(
    world: &mut acacia_ecs::World,
    project_path: &Path,
) -> SettingsLoadReport {
    let scan = scan_authored_settings_dir_report(project_path);
    load_scanned_settings(world, scan)
}

#[cfg(feature = "std")]
fn load_scanned_settings(
    world: &mut acacia_ecs::World,
    scan: super::files::SettingsScan,
) -> SettingsLoadReport {
    let mut report = SettingsLoadReport {
        errors: scan.errors,
    };
    if !report.is_success() {
        report.log_errors();
        return report;
    }
    report.extend(load_matching_settings_tables(
        world,
        scan.files
            .into_iter()
            .map(|file| (Some(file.scope), file.key, file.data)),
    ));
    report.log_errors();
    report
}

/// Load parsed settings tables and apply them to the world using the
/// registered settings providers.
pub fn load_settings_tables(
    world: &mut acacia_ecs::World,
    files: impl IntoIterator<Item = (String, Table)>,
) -> SettingsLoadReport {
    let report = load_matching_settings_tables(
        world,
        files.into_iter().map(|(key, table)| (None, key, table)),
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
            .map(|(scope, key, table)| (Some(scope), key, table)),
    );
    report.log_errors();
    report
}

fn load_matching_settings_tables(
    world: &mut acacia_ecs::World,
    files: impl IntoIterator<Item = (Option<SettingsScope>, String, Table)>,
) -> SettingsLoadReport {
    let files = files.into_iter().collect::<Vec<_>>();
    let Some(registry) = world.get_resource::<SettingsRegistry>() else {
        if files.is_empty() {
            return SettingsLoadReport::default();
        }
        return SettingsLoadReport {
            errors: files
                .into_iter()
                .map(|(scope, key, _)| {
                    let scope = scope
                        .map(SettingsScope::directory_name)
                        .unwrap_or("unspecified");
                    format!(
                        "Cannot load settings '{key}' from scope '{scope}': no SettingsRegistry is installed"
                    )
                })
                .collect(),
        };
    };

    let mut to_load = Vec::with_capacity(files.len());
    let mut errors = Vec::new();
    for (scope, key, table) in files {
        if key.trim_ascii().is_empty() {
            errors.push("Cannot load settings with an empty key".to_string());
            continue;
        }
        let Some(descriptor) = registry.get(&key) else {
            errors.push(format!(
                "Cannot load settings '{key}': no registered settings provider owns that key"
            ));
            continue;
        };
        if let Some(scope) = scope {
            if descriptor.scope != scope {
                errors.push(format!(
                    "Cannot load settings '{key}' from scope '{}': its provider requires scope '{}'",
                    scope.directory_name(),
                    descriptor.scope.directory_name()
                ));
                continue;
            }
        }
        to_load.push((descriptor.prepare_fn, key, table));
    }
    drop(registry);
    if !errors.is_empty() {
        return SettingsLoadReport { errors };
    }

    let mut prepared = Vec::with_capacity(to_load.len());
    for (prepare, key, table) in to_load {
        match prepare(world, &table) {
            Ok(apply) => prepared.push(apply),
            Err(error) => errors.push(format!("Failed to load settings '{key}': {error}")),
        }
    }
    if !errors.is_empty() {
        return SettingsLoadReport { errors };
    }

    for apply in prepared {
        apply(world);
    }

    SettingsLoadReport { errors }
}

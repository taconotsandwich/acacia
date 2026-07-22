use std::path::Path;

#[cfg(any(feature = "authoring", test))]
use super::files::scan_authored_settings_dir_report;
use super::files::{scan_settings_dir_report, SettingsScope};
use super::SettingsRegistry;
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
pub fn load_all_settings(world: &mut acacia_ecs::World, project_path: &Path) -> SettingsLoadReport {
    let scan = scan_settings_dir_report(project_path);
    load_scanned_settings(world, scan)
}

/// Load authored project settings for editor play and inspection.
#[cfg(any(feature = "authoring", test))]
pub fn load_all_authored_settings(
    world: &mut acacia_ecs::World,
    project_path: &Path,
) -> SettingsLoadReport {
    let scan = scan_authored_settings_dir_report(project_path);
    load_scanned_settings(world, scan)
}

fn load_scanned_settings(
    world: &mut acacia_ecs::World,
    scan: super::files::SettingsScan,
) -> SettingsLoadReport {
    let mut report = SettingsLoadReport {
        errors: scan.errors,
    };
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
    let Some(registry) = world.get_resource::<SettingsRegistry>() else {
        return SettingsLoadReport::default();
    };

    let to_load: Vec<_> = files
        .into_iter()
        .filter_map(|(scope, key, table)| {
            let descriptor = registry.descriptors.iter().find(|descriptor| {
                descriptor.key == key && scope.is_none_or(|scope| descriptor.scope == scope)
            })?;
            Some((descriptor.load_fn, key, table))
        })
        .collect();

    let mut errors = Vec::new();
    for (load, key, table) in to_load {
        if let Err(error) = load(world, &table) {
            errors.push(format!("Failed to load settings '{key}': {error}"));
        }
    }

    SettingsLoadReport { errors }
}

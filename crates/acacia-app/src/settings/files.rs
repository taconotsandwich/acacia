use std::path::{Path, PathBuf};

use acacia_binary::{Table, Value};

pub(super) struct SettingsScan {
    pub files: Vec<SettingsFile>,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettingsScanError {
    errors: Vec<String>,
}

impl SettingsScanError {
    pub fn errors(&self) -> &[String] {
        &self.errors
    }
}

impl std::fmt::Display for SettingsScanError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.errors.join("; "))
    }
}

impl std::error::Error for SettingsScanError {}

impl SettingsScan {
    fn into_result(self) -> Result<Vec<SettingsFile>, SettingsScanError> {
        if self.errors.is_empty() {
            Ok(self.files)
        } else {
            Err(SettingsScanError {
                errors: self.errors,
            })
        }
    }
}

/// Physical scope of a project-owned settings file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsScope {
    Project,
    User,
    Player,
}

impl SettingsScope {
    pub const RUNTIME: [Self; 2] = [Self::Project, Self::Player];

    pub const fn directory_name(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::User => "user",
            Self::Player => "player",
        }
    }

    pub fn directory(self, project_path: &Path) -> PathBuf {
        project_path.join("settings").join(self.directory_name())
    }

    pub fn file(self, project_path: &Path, key: &str) -> PathBuf {
        self.directory(project_path)
            .join(format!("{key}.acaciadata"))
    }
}

/// A loaded `.acaciadata` file from a project-owned settings scope.
#[derive(Debug)]
pub struct SettingsFile {
    pub scope: SettingsScope,
    pub key: String,
    pub path: PathBuf,
    pub data: Table,
}

/// Decode a staged settings file from the binary runtime representation.
pub fn decode_settings_table(bytes: &[u8]) -> Result<Table, String> {
    match acacia_binary::binary_value::decode(bytes) {
        Ok(Value::Table(table)) => Ok(table),
        Ok(_) => Err("settings root is not a table".to_string()),
        Err(error) => Err(error.to_string()),
    }
}

/// Decode a project source settings file for editor authoring.
#[cfg(any(feature = "authoring", test))]
pub fn decode_authored_settings_table(bytes: &[u8]) -> Result<Table, String> {
    let text = std::str::from_utf8(bytes).map_err(|error| error.to_string())?;
    toml::from_str(text).map_err(|error| error.to_string())
}

/// Scan runtime-authoritative project and player settings directories.
/// Missing directories are not errors. User scope is editor-only.
pub fn scan_settings_dir(project_path: &Path) -> Result<Vec<SettingsFile>, SettingsScanError> {
    scan_settings_dir_report(project_path).into_result()
}

pub(super) fn scan_settings_dir_report(project_path: &Path) -> SettingsScan {
    scan_settings_dir_with(project_path, decode_settings_table)
}

/// Scan authored project settings for editor play and inspection.
#[cfg(any(feature = "authoring", test))]
pub fn scan_authored_settings_dir(
    project_path: &Path,
) -> Result<Vec<SettingsFile>, SettingsScanError> {
    scan_authored_settings_dir_report(project_path).into_result()
}

#[cfg(any(feature = "authoring", test))]
pub(super) fn scan_authored_settings_dir_report(project_path: &Path) -> SettingsScan {
    scan_settings_dir_with(project_path, decode_authored_settings_table)
}

fn scan_settings_dir_with(
    project_path: &Path,
    decode: fn(&[u8]) -> Result<Table, String>,
) -> SettingsScan {
    let mut entries = Vec::new();
    let mut errors = Vec::new();
    for scope in SettingsScope::RUNTIME {
        let settings_dir = scope.directory(project_path);
        let read_dir = match std::fs::read_dir(&settings_dir) {
            Ok(directory) => directory,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                errors.push(format!(
                    "Failed to scan settings directory {}: {error}",
                    settings_dir.display()
                ));
                continue;
            }
        };

        for entry in read_dir {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    errors.push(format!(
                        "Failed to read an entry from settings directory {}: {error}",
                        settings_dir.display()
                    ));
                    continue;
                }
            };
            let path = entry.path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("acaciadata") {
                continue;
            }
            let Some(stem) = path.file_stem() else {
                errors.push(format!("Settings file {} has no file stem", path.display()));
                continue;
            };
            let Some(key) = stem.to_str() else {
                errors.push(format!(
                    "Settings file {} has a non-UTF-8 file stem",
                    path.display()
                ));
                continue;
            };
            if key.trim().is_empty() {
                errors.push(format!(
                    "Settings file {} has an empty file stem",
                    path.display()
                ));
                continue;
            }

            match std::fs::read(&path) {
                Ok(bytes) => match decode(&bytes) {
                    Ok(data) => entries.push(SettingsFile {
                        scope,
                        key: key.to_string(),
                        path,
                        data,
                    }),
                    Err(error) => {
                        errors.push(format!("Failed to parse {}: {error}", path.display()));
                    }
                },
                Err(error) => {
                    errors.push(format!("Failed to read {}: {error}", path.display()));
                }
            }
        }
    }

    entries.sort_by(|left, right| {
        left.key.cmp(&right.key).then_with(|| {
            left.scope
                .directory_name()
                .cmp(right.scope.directory_name())
        })
    });
    SettingsScan {
        files: entries,
        errors,
    }
}

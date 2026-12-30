#[cfg(any(feature = "std", feature = "authoring", test))]
use alloc::string::ToString;
#[cfg(feature = "std")]
use alloc::{format, string::String, vec::Vec};
#[cfg(feature = "std")]
use std::path::{Path, PathBuf};

use acacia_binary::{Table, Value};

#[derive(Debug, thiserror::Error)]
pub enum SettingsDecodeError {
    #[error("{0}")]
    Binary(#[from] acacia_binary::BinaryError),
    #[error("settings root is not a table")]
    RootNotTable,
    #[cfg(any(feature = "authoring", test))]
    #[error("{0}")]
    InvalidUtf8(#[from] core::str::Utf8Error),
    #[cfg(any(feature = "authoring", test))]
    #[error("{0}")]
    Toml(#[from] toml::de::Error),
    #[cfg(any(feature = "authoring", test))]
    #[error("settings source contains a reserved table-order key")]
    ReservedTableOrderKey,
}

#[cfg(feature = "std")]
pub(super) struct SettingsScan {
    pub files: Vec<SettingsFile>,
    pub errors: Vec<String>,
}

#[cfg(feature = "std")]
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[error("{}", .errors.join("; "))]
pub struct SettingsScanError {
    errors: Vec<String>,
}

#[cfg(feature = "std")]
impl SettingsScanError {
    pub fn errors(&self) -> &[String] {
        &self.errors
    }
}

#[cfg(feature = "std")]
impl SettingsScan {
    fn into_result(self) -> Result<Vec<SettingsFile>, SettingsScanError> {
        if self.errors.is_empty() {
            Ok(self.files)
        } else {
            Err(SettingsScanError { errors: self.errors })
        }
    }
}

/// Physical scope of a project's settings file: project and player settings
/// belong to the project and live in it, user settings belong to the current
/// user and live with the user, outside it.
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
}

#[cfg(feature = "std")]
impl SettingsScope {
    /// The directory holding this scope's settings of the project at
    /// `project_path`, or of a build whose data is there. Project and player
    /// settings are under its `settings` directory. User settings are in the
    /// settings directory the current user's directories `user` keep for the
    /// project, never in the project, where they would be committed and
    /// shipped; without `user` they have none.
    pub fn directory(self, project_path: &Path, user: Option<&acacia_paths::AcaciaPaths>) -> Option<PathBuf> {
        match self {
            Self::Project | Self::Player => Some(project_path.join("settings").join(self.directory_name())),
            Self::User => user.map(|paths| paths.project_settings_dir(project_path)),
        }
    }

    /// The file holding this scope's `key` settings, in
    /// [`Self::directory`].
    pub fn file(self, project_path: &Path, user: Option<&acacia_paths::AcaciaPaths>, key: &str) -> Option<PathBuf> {
        self.directory(project_path, user)
            .map(|directory| directory.join(format!("{key}.acaciadata")))
    }
}

/// The settings files of a runtime scope that only authoring tools read, by
/// scope and key: the player's `persistence` settings, which a build bakes
/// into `runtime.bin` and Play's persistence setup reads, and the project's
/// `testing` settings, which only the test runner reads. No player or Play
/// world registers a provider for either, and the settings loader refuses a
/// key without one, so neither may be staged by a build or loaded into a
/// game's world.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
const AUTHORING_ONLY_SETTINGS: [(SettingsScope, &str); 2] = [
    (SettingsScope::Player, "persistence"),
    (SettingsScope::Project, "testing"),
];

/// Whether the `key` settings of `scope` are one of the files only
/// authoring tools read, `AUTHORING_ONLY_SETTINGS`.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn is_authoring_only_settings(scope: SettingsScope, key: &str) -> bool {
    AUTHORING_ONLY_SETTINGS
        .iter()
        .any(|(only_scope, only_key)| *only_scope == scope && *only_key == key)
}

/// A loaded `.acaciadata` file from a project-owned settings scope.
#[derive(Clone, Debug)]
#[cfg(feature = "std")]
pub struct SettingsFile {
    pub scope: SettingsScope,
    pub key: String,
    pub path: PathBuf,
    pub data: Table,
}

/// Decode a staged settings file from the binary runtime representation.
pub fn decode_settings_table(bytes: &[u8]) -> Result<Table, SettingsDecodeError> {
    match acacia_binary::binary_value::decode(bytes)? {
        Value::Table(table) => Ok(table),
        _ => Err(SettingsDecodeError::RootNotTable),
    }
}

/// Decode a project source settings file for editor authoring.
#[cfg(any(feature = "authoring", test))]
pub fn decode_authored_settings_table(bytes: &[u8]) -> Result<Table, SettingsDecodeError> {
    let text = core::str::from_utf8(bytes)?;
    let mut table: Table = toml::from_str(text)?;
    if table.contains_key(super::order::SETTINGS_TABLE_ORDER_KEY) {
        return Err(SettingsDecodeError::ReservedTableOrderKey);
    }
    let parsed = toml::de::DeTable::parse(text)?;
    table.insert(
        super::order::SETTINGS_TABLE_ORDER_KEY.to_string(),
        super::order::capture_table_order(parsed.get_ref()),
    );
    Ok(table)
}

/// Scan runtime-authoritative project and player settings directories.
/// Missing directories are not errors. User scope is editor-only.
#[cfg(feature = "std")]
pub fn scan_settings_dir(project_path: &Path) -> Result<Vec<SettingsFile>, SettingsScanError> {
    scan_settings_dir_report(project_path).into_result()
}

#[cfg(feature = "std")]
pub(super) fn scan_settings_dir_report(project_path: &Path) -> SettingsScan {
    scan_settings_dir_with(project_path, decode_settings_table)
}

/// Scan authored project settings for editor play and inspection.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn scan_authored_settings_dir(project_path: &Path) -> Result<Vec<SettingsFile>, SettingsScanError> {
    scan_authored_settings_dir_report(project_path).into_result()
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub(super) fn scan_authored_settings_dir_report(project_path: &Path) -> SettingsScan {
    scan_settings_dir_with(project_path, decode_authored_settings_table)
}

#[cfg(feature = "std")]
fn scan_settings_dir_with(
    project_path: &Path,
    decode: fn(&[u8]) -> Result<Table, SettingsDecodeError>,
) -> SettingsScan {
    let mut entries = Vec::new();
    let mut errors = Vec::new();
    for scope in SettingsScope::RUNTIME {
        let Some(settings_dir) = scope.directory(project_path, None) else {
            continue;
        };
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
                errors.push(format!("Settings file {} has a non-UTF-8 file stem", path.display()));
                continue;
            };
            if key.trim_ascii().is_empty() {
                errors.push(format!("Settings file {} has an empty file stem", path.display()));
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
        left.key
            .cmp(&right.key)
            .then_with(|| left.scope.directory_name().cmp(right.scope.directory_name()))
    });
    SettingsScan { files: entries, errors }
}

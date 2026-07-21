use std::path::{Path, PathBuf};

pub(super) struct SettingsScan {
    pub files: Vec<SettingsFile>,
    pub errors: Vec<String>,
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
pub struct SettingsFile {
    pub scope: SettingsScope,
    pub key: String,
    pub path: PathBuf,
    pub data: toml::Table,
}

/// Decode a staged settings file: binary `AVAL` payloads (shipped builds) decode
/// through the binary value codec; any other bytes are treated as authored TOML
/// text (editor/dev source). The settings root is always a table.
pub fn decode_settings_table(bytes: &[u8]) -> Result<toml::Table, String> {
    if bytes.starts_with(b"AVAL") {
        match acacia_binary::binary_value::decode(bytes) {
            Ok(toml::Value::Table(table)) => Ok(table),
            Ok(_) => Err("settings root is not a table".to_string()),
            Err(e) => Err(e.to_string()),
        }
    } else {
        let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
        text.parse::<toml::Table>().map_err(|e| e.to_string())
    }
}

/// Scan runtime-authoritative project and player settings directories.
/// Missing directories are not errors. User scope is editor-only.
pub fn scan_settings_dir(project_path: &Path) -> Vec<SettingsFile> {
    let scan = scan_settings_dir_report(project_path);
    for error in scan.errors {
        tracing::warn!("{error}");
    }
    scan.files
}

pub(super) fn scan_settings_dir_report(project_path: &Path) -> SettingsScan {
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
            let Some(key) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if key.is_empty() {
                continue;
            }

            match std::fs::read(&path) {
                Ok(bytes) => match decode_settings_table(&bytes) {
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

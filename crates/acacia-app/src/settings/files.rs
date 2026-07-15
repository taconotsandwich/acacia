use std::path::{Path, PathBuf};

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

/// Scan runtime-authoritative project and player settings directories.
/// Missing directories are not errors. User scope is editor-only.
pub fn scan_settings_dir(project_path: &Path) -> Vec<SettingsFile> {
    let mut entries = Vec::new();
    for scope in SettingsScope::RUNTIME {
        let settings_dir = scope.directory(project_path);
        let read_dir = match std::fs::read_dir(&settings_dir) {
            Ok(directory) => directory,
            Err(_) => continue,
        };

        for entry in read_dir.flatten() {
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

            match std::fs::read_to_string(&path) {
                Ok(content) => match content.parse::<toml::Table>() {
                    Ok(data) => entries.push(SettingsFile {
                        scope,
                        key: key.to_string(),
                        path,
                        data,
                    }),
                    Err(err) => tracing::warn!("Failed to parse {}: {err}", path.display()),
                },
                Err(err) => tracing::warn!("Failed to read {}: {err}", path.display()),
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
    entries
}

use std::path::{Path, PathBuf};

use uuid::Uuid;

const APPLICATION_DIRECTORY: &str = "acacia";

#[derive(Debug, thiserror::Error)]
pub enum AcaciaPathError {
    #[error("the platform {0} directory is unavailable")]
    MissingPlatformDirectory(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcaciaPaths {
    settings_dir: PathBuf,
    state_dir: PathBuf,
    data_dir: PathBuf,
    cache_dir: PathBuf,
    logs_dir: PathBuf,
}

impl AcaciaPaths {
    pub fn discover() -> Result<Self, AcaciaPathError> {
        let config_root = dirs::config_dir()
            .ok_or(AcaciaPathError::MissingPlatformDirectory("configuration"))?;
        let local_data_root = dirs::data_local_dir()
            .ok_or(AcaciaPathError::MissingPlatformDirectory("local data"))?;
        let cache_root = dirs::cache_dir()
            .ok_or(AcaciaPathError::MissingPlatformDirectory("cache"))?;
        let state_dir = dirs::state_dir()
            .map(|root| root.join(APPLICATION_DIRECTORY))
            .unwrap_or_else(|| {
                local_data_root
                    .join(APPLICATION_DIRECTORY)
                    .join("state")
            });
        let logs_dir = platform_logs_dir(&state_dir)?;

        Ok(Self {
            settings_dir: config_root
                .join(APPLICATION_DIRECTORY)
                .join("settings"),
            state_dir,
            data_dir: local_data_root
                .join(APPLICATION_DIRECTORY)
                .join("data"),
            cache_dir: cache_root.join(APPLICATION_DIRECTORY),
            logs_dir,
        })
    }

    pub fn from_root(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref();
        Self {
            settings_dir: root.join("settings"),
            state_dir: root.join("state"),
            data_dir: root.join("data"),
            cache_dir: root.join("cache"),
            logs_dir: root.join("logs"),
        }
    }

    pub fn settings_dir(&self) -> &Path {
        &self.settings_dir
    }

    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    pub fn logs_dir(&self) -> &Path {
        &self.logs_dir
    }

    pub fn launcher_settings_file(&self) -> PathBuf {
        self.settings_dir.join("launcher.toml")
    }

    pub fn launcher_state_file(&self) -> PathBuf {
        self.state_dir.join("launcher.toml")
    }

    pub fn launcher_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("launcher")
    }

    pub fn launcher_logs_dir(&self) -> PathBuf {
        self.logs_dir.join("launcher")
    }

    pub fn editor_recents_file(&self) -> PathBuf {
        self.state_dir.join("editor").join("recent-projects.toml")
    }

    pub fn project_state_dir(&self, project_root: &Path) -> PathBuf {
        self.state_dir
            .join("projects")
            .join(project_path_key(project_root))
    }

    pub fn dock_layout_file(&self, project_root: &Path) -> PathBuf {
        self.project_state_dir(project_root)
            .join("editor")
            .join("dock-layout.toml")
    }

    pub fn editor_play_user_data_dir(&self, project_root: &Path) -> PathBuf {
        self.project_state_dir(project_root)
            .join("editor")
            .join("play-user-data")
    }

    pub fn package_overrides_file(&self, project_root: &Path) -> PathBuf {
        self.settings_dir
            .join("projects")
            .join(project_path_key(project_root))
            .join("package-overrides.toml")
    }

    pub fn package_git_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("packages").join("git")
    }

    pub fn package_registry_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("packages").join("registry")
    }

    pub fn templates_dir(&self) -> PathBuf {
        self.data_dir.join("templates")
    }
}

pub fn project_path_key(project_root: &Path) -> String {
    let normalized = project_root
        .canonicalize()
        .unwrap_or_else(|_| project_root.to_path_buf());
    let identity = format!("acacia://project-path/{}", normalized.to_string_lossy());
    Uuid::new_v5(&Uuid::NAMESPACE_URL, identity.as_bytes())
        .simple()
        .to_string()
}

#[cfg(target_os = "macos")]
fn platform_logs_dir(_state_dir: &Path) -> Result<PathBuf, AcaciaPathError> {
    dirs::home_dir()
        .map(|home| home.join("Library").join("Logs").join(APPLICATION_DIRECTORY))
        .ok_or(AcaciaPathError::MissingPlatformDirectory("logs"))
}

#[cfg(not(target_os = "macos"))]
fn platform_logs_dir(state_dir: &Path) -> Result<PathBuf, AcaciaPathError> {
    Ok(state_dir.join("logs"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_root_partitions_settings_state_data_cache_and_logs() {
        let paths = AcaciaPaths::from_root("/tmp/acacia-user-root");

        assert_eq!(
            paths.launcher_settings_file(),
            PathBuf::from("/tmp/acacia-user-root/settings/launcher.toml")
        );
        assert_eq!(
            paths.launcher_state_file(),
            PathBuf::from("/tmp/acacia-user-root/state/launcher.toml")
        );
        assert_eq!(
            paths.launcher_cache_dir(),
            PathBuf::from("/tmp/acacia-user-root/cache/launcher")
        );
        assert_eq!(
            paths.launcher_logs_dir(),
            PathBuf::from("/tmp/acacia-user-root/logs/launcher")
        );
        assert_eq!(
            paths.templates_dir(),
            PathBuf::from("/tmp/acacia-user-root/data/templates")
        );
    }

    #[test]
    fn canonical_project_paths_share_one_state_key() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("project");
        std::fs::create_dir(&project).unwrap();

        assert_eq!(project_path_key(&project), project_path_key(&project.join(".")));
    }

    #[test]
    fn different_projects_have_different_state_keys() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();

        assert_ne!(project_path_key(&first), project_path_key(&second));
    }

    #[test]
    fn dock_layout_is_outside_the_project() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("project");
        let user_root = temp.path().join("user");
        std::fs::create_dir(&project).unwrap();
        let paths = AcaciaPaths::from_root(&user_root);

        let layout = paths.dock_layout_file(&project);

        assert!(layout.starts_with(user_root.join("state/projects")));
        assert!(!layout.starts_with(project));
    }

    #[test]
    fn per_project_user_files_are_outside_the_project() {
        let temp = tempfile::tempdir().unwrap();
        let project = temp.path().join("project");
        let user_root = temp.path().join("user");
        std::fs::create_dir(&project).unwrap();
        let paths = AcaciaPaths::from_root(&user_root);

        let overrides = paths.package_overrides_file(&project);
        let play_data = paths.editor_play_user_data_dir(&project);

        assert!(overrides.starts_with(user_root.join("settings/projects")));
        assert!(play_data.starts_with(user_root.join("state/projects")));
        assert!(!overrides.starts_with(&project));
        assert!(!play_data.starts_with(&project));
    }
}

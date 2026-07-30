use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use super::git_process::{
    apply_isolated_git_environment, create_isolated_git_config, validate_isolated_git_config,
};

#[derive(Debug)]
pub(in crate::scenario) struct ChildEnvironment {
    home: PathBuf,
    xdg_cache: PathBuf,
    xdg_config: PathBuf,
    xdg_data: PathBuf,
    xdg_state: PathBuf,
    local_app_data: PathBuf,
    git_config: PathBuf,
}

impl ChildEnvironment {
    pub(in crate::scenario) fn create(scenario_root: &Path) -> Result<Self, String> {
        let root = scenario_root.join("package-cli-user");
        let mut environment = Self {
            home: root.join("home"),
            xdg_cache: root.join("cache"),
            xdg_config: root.join("config"),
            xdg_data: root.join("data"),
            xdg_state: root.join("state"),
            local_app_data: root.join("local-app-data"),
            git_config: root.join("gitconfig"),
        };
        for directory in [
            &environment.home,
            &environment.xdg_cache,
            &environment.xdg_config,
            &environment.xdg_data,
            &environment.xdg_state,
            &environment.local_app_data,
        ] {
            fs::create_dir_all(directory)
                .map_err(|error| format!("create child-only user directory: {error}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;

                fs::set_permissions(directory, fs::Permissions::from_mode(0o700))
                    .map_err(|error| format!("make child-only user directory private: {error}"))?;
            }
        }
        environment.git_config = create_isolated_git_config(&environment.git_config)?;
        Ok(environment)
    }

    pub(in crate::scenario) fn registry_root(&self) -> PathBuf {
        self.application_cache_root().join("packages/registry")
    }

    pub(in crate::scenario) fn git_cache_root(&self) -> PathBuf {
        self.application_cache_root().join("packages/git")
    }

    fn application_cache_root(&self) -> PathBuf {
        #[cfg(target_os = "macos")]
        let cache = self.home.join("Library/Caches");
        #[cfg(target_os = "windows")]
        let cache = self.local_app_data.clone();
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let cache = self.xdg_cache.clone();
        cache.join("acacia")
    }

    pub(in crate::scenario) fn apply(&self, command: &mut Command) {
        apply_isolated_git_environment(command, &self.git_config);
        command
            .env("HOME", &self.home)
            .env("XDG_CACHE_HOME", &self.xdg_cache)
            .env("XDG_CONFIG_HOME", &self.xdg_config)
            .env("XDG_DATA_HOME", &self.xdg_data)
            .env("XDG_STATE_HOME", &self.xdg_state)
            .env("LOCALAPPDATA", &self.local_app_data)
            .env("APPDATA", &self.local_app_data);
    }

    pub(in crate::scenario) fn validate(&self) -> Result<(), String> {
        validate_isolated_git_config(&self.git_config)
            .map_err(|error| format!("package CLI isolated Git config: {error}"))
    }
}

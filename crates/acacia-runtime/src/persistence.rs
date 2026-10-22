use std::path::Path;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

use acacia_app::App;

use crate::RuntimeConfig;

pub(crate) fn configure_persistence(
    app: &mut App,
    config: &RuntimeConfig,
    #[cfg(feature = "project-tests")] user_root: Option<&Path>,
) -> Result<(), String> {
    #[cfg(not(feature = "project-tests"))]
    let user_root: Option<&Path> = None;
    install_persistence(app, config, user_root)
}

/// The save data a player of a project that is not packed keeps: where the
/// packed player of the same project keeps it, and protected the same way.
#[cfg(not(target_arch = "wasm32"))]
pub struct PlayerPersistence {
    config: RuntimeConfig,
}

#[cfg(not(target_arch = "wasm32"))]
impl PlayerPersistence {
    /// The save data of the project named `project_name`, with the
    /// persistence settings its build bakes into the player.
    pub fn new(
        project_name: String,
        max_save_slots: u32,
        encryption: String,
        integrity: String,
        secret_key_env: Option<String>,
    ) -> Self {
        Self {
            config: RuntimeConfig {
                project_name,
                max_save_slots,
                persistence_encryption: encryption,
                persistence_integrity: integrity,
                persistence_secret_key_env: secret_key_env,
                ..RuntimeConfig::default()
            },
        }
    }

    /// Where the save data is kept: in `user_root` when the host names one,
    /// otherwise in the platform's data directory under the project's name.
    pub fn root(&self, user_root: Option<&Path>) -> Result<PathBuf, String> {
        save_root(&self.config, user_root)
    }

    /// Install the save data in `app`, as the player does before its world
    /// loads.
    pub fn configure(&self, app: &mut App, user_root: Option<&Path>) -> Result<(), String> {
        install_persistence(app, &self.config, user_root)
    }
}

fn app_name(config: &RuntimeConfig) -> &str {
    if config.project_name.is_empty() {
        "acacia"
    } else {
        config.project_name.as_str()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn save_root(config: &RuntimeConfig, user_root: Option<&Path>) -> Result<PathBuf, String> {
    match user_root {
        Some(root) => Ok(root.to_owned()),
        None => acacia_storage::FilesystemBackend::for_app(app_name(config))
            .map(|backend| backend.root().to_owned())
            .map_err(|error| format!("failed to configure persistence backend: {error}")),
    }
}

fn install_persistence(
    app: &mut App,
    config: &RuntimeConfig,
    user_root: Option<&Path>,
) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    {
        let user_namespace = user_root.map(|root| root.to_string_lossy());
        let namespace = user_namespace.as_deref().unwrap_or(app_name(config));
        let protection = config
            .persistence_encryption
            .parse::<acacia_storage::PersistenceEncryption>()
            .and_then(|encryption| {
                config
                    .persistence_integrity
                    .parse::<acacia_storage::PersistenceIntegrity>()
                    .map(|integrity| (encryption, integrity))
            });
        return match protection {
            Ok((
                acacia_storage::PersistenceEncryption::None,
                acacia_storage::PersistenceIntegrity::None,
            )) => {
                app.world
                    .insert_resource(acacia_storage::PersistenceManager::browser(
                        namespace,
                        config.max_save_slots,
                    ));
                Ok(())
            }
            Ok(_) => Err("browser persistence protection is not supported".to_string()),
            Err(err) => Err(format!("failed to configure browser persistence: {err}")),
        };
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let protection = persistence_protection_from_config(config)
            .map_err(|error| format!("failed to configure persistence protection: {error}"))?;
        let backend = acacia_storage::FilesystemBackend::new(save_root(config, user_root)?);
        let manager = match protection {
            Some(protection) => acacia_storage::PersistenceManager::new(
                acacia_storage::ProtectedBackend::new(backend, protection),
                config.max_save_slots,
            ),
            None => acacia_storage::PersistenceManager::new(backend, config.max_save_slots),
        };
        app.world.insert_resource(manager);
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn persistence_protection_from_config(
    config: &RuntimeConfig,
) -> Result<Option<acacia_storage::PersistenceProtection>, acacia_storage::PersistenceError> {
    let encryption = config
        .persistence_encryption
        .parse::<acacia_storage::PersistenceEncryption>()?;
    let integrity = config
        .persistence_integrity
        .parse::<acacia_storage::PersistenceIntegrity>()?;
    if encryption == acacia_storage::PersistenceEncryption::None
        && integrity == acacia_storage::PersistenceIntegrity::None
    {
        return Ok(None);
    }

    acacia_storage::PersistenceProtection::from_env(
        encryption,
        integrity,
        config.persistence_secret_key_env.as_deref(),
    )
    .map(Some)
}

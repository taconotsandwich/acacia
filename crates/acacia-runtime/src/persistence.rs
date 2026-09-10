use acacia_app::App;

use crate::RuntimeConfig;

pub(crate) fn configure_persistence(
    app: &mut App,
    config: &RuntimeConfig,
    #[cfg(feature = "project-tests")] user_root: Option<&std::path::Path>,
) -> Result<(), String> {
    let app_name = if config.project_name.is_empty() {
        "acacia"
    } else {
        config.project_name.as_str()
    };

    #[cfg(target_arch = "wasm32")]
    {
        #[cfg(not(feature = "project-tests"))]
        let user_root: Option<&std::path::Path> = None;
        let user_namespace = user_root.map(|root| root.to_string_lossy());
        let app_name = user_namespace.as_deref().unwrap_or(app_name);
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
                        app_name,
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
        #[cfg(not(feature = "project-tests"))]
        let user_root: Option<&std::path::Path> = None;
        let protection = persistence_protection_from_config(config)
            .map_err(|error| format!("failed to configure persistence protection: {error}"))?;
        let backend = match user_root {
            Some(root) => acacia_storage::FilesystemBackend::new(root.to_owned()),
            None => acacia_storage::FilesystemBackend::for_app(app_name)
                .map_err(|error| format!("failed to configure persistence backend: {error}"))?,
        };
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

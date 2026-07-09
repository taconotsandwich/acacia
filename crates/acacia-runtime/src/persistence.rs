use acacia_app::App;

use crate::RuntimeConfig;

pub(crate) fn configure_persistence(app: &mut App, config: &RuntimeConfig) {
    let app_name = if config.project_name.is_empty() {
        "acacia"
    } else {
        config.project_name.as_str()
    };

    #[cfg(target_arch = "wasm32")]
    {
        let protection = config
            .persistence_encryption
            .parse::<acacia_storage::PersistenceEncryption>()
            .and_then(|encryption| {
                config
                    .persistence_integrity
                    .parse::<acacia_storage::PersistenceIntegrity>()
                    .map(|integrity| (encryption, integrity))
            });
        match protection {
            Ok((
                acacia_storage::PersistenceEncryption::None,
                acacia_storage::PersistenceIntegrity::None,
            )) => {
                app.world
                    .insert_resource(acacia_storage::PersistenceManager::browser(
                        app_name,
                        config.max_save_slots,
                    ));
            }
            Ok(_) => {
                tracing::warn!(
                    "browser persistence protection is not supported; persistence backend disabled"
                );
            }
            Err(err) => tracing::warn!("failed to configure browser persistence: {err}"),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    let manager = match persistence_protection_from_config(config) {
        Ok(Some(protection)) => acacia_storage::PersistenceManager::desktop_with_protection(
            app_name,
            config.max_save_slots,
            protection,
        ),
        Ok(None) => acacia_storage::PersistenceManager::desktop(app_name, config.max_save_slots),
        Err(err) => {
            tracing::warn!("failed to configure persistence protection: {err}");
            return;
        }
    };

    #[cfg(not(target_arch = "wasm32"))]
    match manager {
        Ok(manager) => app.world.insert_resource(manager),
        Err(err) => tracing::warn!("failed to configure persistence backend: {err}"),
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

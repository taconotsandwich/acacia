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
            .parse::<acacia_asset::persistence::PersistenceEncryption>()
            .and_then(|encryption| {
                config
                    .persistence_integrity
                    .parse::<acacia_asset::persistence::PersistenceIntegrity>()
                    .map(|integrity| (encryption, integrity))
            });
        match protection {
            Ok((
                acacia_asset::persistence::PersistenceEncryption::None,
                acacia_asset::persistence::PersistenceIntegrity::None,
            )) => {
                app.world
                    .insert_resource(acacia_asset::PersistenceManager::browser(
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
        Ok(Some(protection)) => acacia_asset::PersistenceManager::desktop_with_protection(
            app_name,
            config.max_save_slots,
            protection,
        ),
        Ok(None) => acacia_asset::PersistenceManager::desktop(app_name, config.max_save_slots),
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
) -> Result<Option<acacia_asset::persistence::PersistenceProtection>, acacia_asset::PersistenceError>
{
    let encryption = config
        .persistence_encryption
        .parse::<acacia_asset::persistence::PersistenceEncryption>()?;
    let integrity = config
        .persistence_integrity
        .parse::<acacia_asset::persistence::PersistenceIntegrity>()?;
    if encryption == acacia_asset::persistence::PersistenceEncryption::None
        && integrity == acacia_asset::persistence::PersistenceIntegrity::None
    {
        return Ok(None);
    }

    acacia_asset::persistence::PersistenceProtection::from_env(
        encryption,
        integrity,
        config.persistence_secret_key_env.as_deref(),
    )
    .map(Some)
}

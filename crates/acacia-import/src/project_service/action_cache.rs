use std::path::Path;
use std::sync::Arc;

use acacia_asset::ImportTarget;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};
use acacia_project::manifest::{ImportCacheRetry, ProjectManifest};

use crate::action_cache::{ActionCacheTransport, HttpActionCacheTransport};
use crate::pipeline::failure::project_failure;

/// How a service's pipeline uses import caches: the shared action cache, if
/// one is configured, and what it does when a step that read a cache entry
/// fails.
pub(super) struct CacheSettings {
    pub(super) action_cache: Option<Arc<dyn ActionCacheTransport>>,
    pub(super) retry: ImportCacheRetry,
}

/// The project's cache settings from its manifest, with `retry` in place of
/// `[assets] import_cache_retry` when given.
pub(super) fn resolve_project_cache_settings(
    project_root: &Path,
    target: &ImportTarget,
    retry: Option<ImportCacheRetry>,
) -> Result<CacheSettings, ImportFailure> {
    let manifest = ProjectManifest::load(project_root).map_err(|error| {
        project_failure(
            project_root,
            target,
            ImportFailurePhase::Preparation,
            ImportFailureKind::InvalidInput,
            error,
        )
    })?;
    let retry = retry.unwrap_or(manifest.assets.import_cache_retry);
    let Some(config) = manifest.assets.action_cache else {
        return Ok(CacheSettings {
            action_cache: None,
            retry,
        });
    };
    let bearer_token = config
        .bearer_token_env
        .as_deref()
        .map(validate_bearer_token_environment)
        .transpose()
        .map_err(|error| {
            project_failure(
                project_root,
                target,
                ImportFailurePhase::Preparation,
                ImportFailureKind::InvalidInput,
                error,
            )
        })?;
    let transport = HttpActionCacheTransport::new(&config.endpoint, bearer_token.as_deref()).map_err(|error| {
        project_failure(
            project_root,
            target,
            ImportFailurePhase::Preparation,
            ImportFailureKind::InvalidInput,
            error,
        )
    })?;
    Ok(CacheSettings {
        action_cache: Some(Arc::new(transport)),
        retry,
    })
}

fn validate_bearer_token_environment(name: &str) -> Result<String, String> {
    let mut characters = name.chars();
    let canonical = characters
        .next()
        .is_some_and(|character| character == '_' || character.is_ascii_alphabetic())
        && characters.all(|character| character == '_' || character.is_ascii_alphanumeric());
    if !canonical {
        return Err("action cache bearer_token_env must be a canonical environment variable name".to_string());
    }
    std::env::var(name)
        .map_err(|error| format!("action cache bearer token environment variable `{name}` is unavailable: {error}"))
}

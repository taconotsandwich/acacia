use std::fmt;
use std::path::Path;

use acacia_api_manifest::DescriptorManifest;

use super::component_editors::ComponentEditorDomain;

type ManifestResolverFn =
    Box<dyn Fn(&Path) -> Result<DescriptorManifest, Box<dyn std::error::Error + Send + Sync>> + Send + Sync>;

struct ManifestResolver(ManifestResolverFn);

impl fmt::Debug for ManifestResolver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ManifestResolver(..)")
    }
}

/// Session-scoped extension registrations and manifest resolution policy.
#[derive(Debug, Default)]
pub(super) struct ExtensionDomain {
    component_editors: ComponentEditorDomain,
    component_manifest_fallback: Option<DescriptorManifest>,
    component_manifest_resolver: Option<ManifestResolver>,
}

/// Failure refreshing the open project's component descriptor manifest.
#[derive(Debug, thiserror::Error)]
pub enum ComponentManifestRefreshError {
    #[error("{0}")]
    Resolve(#[source] Box<dyn std::error::Error + Send + Sync>),
}

impl ExtensionDomain {
    pub(super) fn from_manifest(manifest: Option<DescriptorManifest>) -> Self {
        Self {
            component_manifest_fallback: manifest,
            ..Self::default()
        }
    }

    pub(super) fn component_editors(&self) -> &ComponentEditorDomain {
        &self.component_editors
    }

    pub(super) fn component_editors_mut(&mut self) -> &mut ComponentEditorDomain {
        &mut self.component_editors
    }

    pub(super) fn set_manifest_fallback(&mut self, manifest: Option<DescriptorManifest>) {
        self.component_manifest_fallback = manifest;
    }

    pub(super) fn set_component_manifest_resolver<F, E>(&mut self, resolver: F)
    where
        F: Fn(&Path) -> Result<DescriptorManifest, E> + Send + Sync + 'static,
        E: Into<Box<dyn std::error::Error + Send + Sync>>,
    {
        self.component_manifest_resolver = Some(ManifestResolver(Box::new(move |path| {
            resolver(path).map_err(Into::into)
        })));
    }

    pub(super) fn resolve_component_manifest(
        &self,
        path: &Path,
    ) -> Result<Option<DescriptorManifest>, ComponentManifestRefreshError> {
        match &self.component_manifest_resolver {
            Some(resolver) => (resolver.0)(path)
                .map(Some)
                .map_err(ComponentManifestRefreshError::Resolve),
            None => Ok(self.component_manifest_fallback.clone()),
        }
    }
}

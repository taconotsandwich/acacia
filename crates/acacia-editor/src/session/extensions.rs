use std::fmt;
use std::path::Path;

use acacia_api_manifest::DescriptorManifest;

use super::component_editors::ComponentEditorDomain;
use super::custom_operations::CustomOperationDomain;
use super::project_context::ComponentManifestRefreshError;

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
    custom_operations: CustomOperationDomain,
    component_manifest_fallback: Option<DescriptorManifest>,
    component_manifest_resolver: Option<ManifestResolver>,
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

    pub(super) fn custom_operations_mut(&mut self) -> &mut CustomOperationDomain {
        &mut self.custom_operations
    }

    pub(super) fn set_manifest_fallback(&mut self, manifest: Option<DescriptorManifest>) {
        self.component_manifest_fallback = manifest;
    }

    pub(super) fn set_component_manifest_resolver<F>(&mut self, resolver: F)
    where
        F: Fn(&Path) -> Result<DescriptorManifest, Box<dyn std::error::Error + Send + Sync>> + Send + Sync + 'static,
    {
        self.component_manifest_resolver = Some(ManifestResolver(Box::new(resolver)));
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

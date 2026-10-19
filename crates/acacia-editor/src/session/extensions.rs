use std::path::Path;

use acacia_api_manifest::DescriptorManifest;

use super::component_editors::ComponentEditorDomain;

type ManifestResolver = fn(&Path) -> Result<DescriptorManifest, String>;

/// Session-scoped extension registrations and manifest resolution policy.
#[derive(Debug, Default)]
pub(super) struct ExtensionDomain {
    component_editors: ComponentEditorDomain,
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

    pub(super) fn set_manifest_fallback(&mut self, manifest: Option<DescriptorManifest>) {
        self.component_manifest_fallback = manifest;
    }

    pub(super) fn set_component_manifest_resolver(
        &mut self,
        resolver: fn(&Path) -> Result<DescriptorManifest, String>,
    ) {
        self.component_manifest_resolver = Some(resolver);
    }

    pub(super) fn resolve_component_manifest(
        &self,
        path: &Path,
    ) -> Result<Option<DescriptorManifest>, String> {
        match self.component_manifest_resolver {
            Some(resolver) => resolver(path).map(Some),
            None => Ok(self.component_manifest_fallback.clone()),
        }
    }
}

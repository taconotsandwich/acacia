use std::{collections::BTreeMap, path::Path};

use acacia_api_manifest::DescriptorManifest;

use super::InspectorEditorDescriptor;

type ManifestResolver = fn(&Path) -> Result<DescriptorManifest, String>;

/// Session-scoped extension registrations and manifest resolution policy.
#[derive(Debug, Default)]
pub(super) struct ExtensionDomain {
    inspector_editors: BTreeMap<String, InspectorEditorDescriptor>,
    startup_inspector_editors: BTreeMap<String, InspectorEditorDescriptor>,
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

    pub(super) fn register_inspector_editor(&mut self, descriptor: InspectorEditorDescriptor) {
        self.inspector_editors
            .insert(descriptor.id.clone(), descriptor);
    }

    pub(super) fn inspector_editors(&self) -> Vec<InspectorEditorDescriptor> {
        let mut editors = self.startup_inspector_editors.clone();
        editors.extend(self.inspector_editors.clone());
        editors.into_values().collect()
    }

    pub(super) fn replace_startup_inspector_editors(
        &mut self,
        descriptors: Vec<InspectorEditorDescriptor>,
    ) {
        self.startup_inspector_editors = descriptors
            .into_iter()
            .map(|descriptor| (descriptor.id.clone(), descriptor))
            .collect();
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

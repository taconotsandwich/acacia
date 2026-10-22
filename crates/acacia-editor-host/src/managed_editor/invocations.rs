use std::collections::BTreeMap;

use acacia_script_manifest::editor::DeclarationError;

use super::ManagedEditorDeclarations;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtensionProvider {
    CoreClr,
    Rust,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtensionInvocations {
    coreclr: bool,
    commands: BTreeMap<String, Result<ExtensionProvider, String>>,
    windows: BTreeMap<String, Result<ExtensionProvider, String>>,
    /// The provider of each gizmo drawer, in the document's drawer order.
    gizmos: Vec<ExtensionProvider>,
    tools: BTreeMap<String, Result<ExtensionProvider, String>>,
    component_editors: BTreeMap<String, Result<ExtensionProvider, String>>,
    overlays: BTreeMap<String, Result<ExtensionProvider, String>>,
    settings_pages: BTreeMap<String, Result<ExtensionProvider, String>>,
    field_drawers: BTreeMap<String, Result<ExtensionProvider, String>>,
}

/// Producer ownership belongs to the loaded session, not the declaration artifact.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadedEditorDeclarations {
    pub document: ManagedEditorDeclarations,
    pub invocations: ExtensionInvocations,
    pub rust_image: Option<acacia_project::native_plugins::editor_image::EditorImage>,
    pub(crate) window_state: Option<super::WindowStateRead>,
}

impl LoadedEditorDeclarations {
    pub fn from_provider(document: ManagedEditorDeclarations, provider: ExtensionProvider) -> Self {
        let mut invocations = ExtensionInvocations {
            coreclr: provider == ExtensionProvider::CoreClr,
            ..Default::default()
        };
        for command in &document.commands {
            insert(&mut invocations.commands, &command.id, Ok(provider));
        }
        for window in &document.windows {
            insert(&mut invocations.windows, &window.id, Ok(provider));
        }
        invocations.gizmos = vec![provider; document.gizmos.len()];
        for tool in &document.tools {
            insert(&mut invocations.tools, &tool.id, Ok(provider));
        }
        for overlay in &document.overlays {
            insert(&mut invocations.overlays, &overlay.id, Ok(provider));
        }
        for page in &document.settings_pages {
            invocations
                .settings_pages
                .entry(page.path.clone())
                .or_insert(Ok(provider));
        }
        for editor in &document.component_editors {
            insert(
                &mut invocations.component_editors,
                &editor.component_type,
                Ok(provider),
            );
        }
        for drawer in &document.field_drawers {
            insert(
                &mut invocations.field_drawers,
                &drawer.attribute,
                Ok(provider),
            );
        }
        Self {
            document,
            invocations,
            rust_image: None,
            window_state: None,
        }
    }

    /// Compose `other` after `self`. Identities both documents declare are
    /// rejected before any route changes.
    pub fn append(
        &mut self,
        other: Self,
        producer: &str,
        other_producer: &str,
    ) -> Result<(), DeclarationError> {
        self.document
            .append(other.document, producer, other_producer)?;
        if other.rust_image.is_some() {
            self.rust_image = other.rust_image;
        }
        if other.window_state.is_some() {
            self.window_state = other.window_state;
        }
        self.invocations.coreclr |= other.invocations.coreclr;
        for (id, provider) in other.invocations.commands {
            insert(&mut self.invocations.commands, &id, provider);
        }
        for (id, provider) in other.invocations.windows {
            insert(&mut self.invocations.windows, &id, provider);
        }
        self.invocations.gizmos.extend(other.invocations.gizmos);
        for (id, provider) in other.invocations.overlays {
            insert(&mut self.invocations.overlays, &id, provider);
        }
        for (path, provider) in other.invocations.settings_pages {
            self.invocations
                .settings_pages
                .entry(path)
                .or_insert(provider);
        }
        for (id, provider) in other.invocations.tools {
            insert(&mut self.invocations.tools, &id, provider);
        }
        for (id, provider) in other.invocations.component_editors {
            insert(&mut self.invocations.component_editors, &id, provider);
        }
        for (id, provider) in other.invocations.field_drawers {
            insert(&mut self.invocations.field_drawers, &id, provider);
        }
        Ok(())
    }
}

impl ExtensionInvocations {
    pub(crate) fn register_windows(
        &mut self,
        windows: &[super::EditorWindowDeclaration],
        owner: ExtensionProvider,
    ) -> Result<(), String> {
        for window in windows {
            if self
                .windows
                .get(&window.id)
                .is_some_and(|provider| *provider != Ok(owner))
            {
                return Err(format!(
                    "Editor window '{}' is already owned by another provider.",
                    window.id
                ));
            }
        }
        for window in windows {
            self.windows.insert(window.id.clone(), Ok(owner));
        }
        self.coreclr |= owner == ExtensionProvider::CoreClr && !windows.is_empty();
        Ok(())
    }

    pub fn uses_coreclr(&self) -> bool {
        self.coreclr
    }
    pub fn command(&self, id: &str) -> Result<ExtensionProvider, String> {
        resolve(&self.commands, id, "command")
    }

    pub fn window(&self, id: &str) -> Result<ExtensionProvider, String> {
        resolve(&self.windows, id, "window")
    }

    /// The provider of each of the document's gizmo drawers, in its order.
    pub fn gizmos(&self) -> &[ExtensionProvider] {
        &self.gizmos
    }

    pub fn tool(&self, id: &str) -> Result<ExtensionProvider, String> {
        resolve(&self.tools, id, "tool")
    }

    pub fn component_editor(&self, component_type: &str) -> Result<ExtensionProvider, String> {
        resolve(&self.component_editors, component_type, "component editor")
    }
    pub fn field_drawer(&self, attribute: &str) -> Result<ExtensionProvider, String> {
        resolve(&self.field_drawers, attribute, "field drawer")
    }

    pub fn overlay(&self, id: &str) -> Result<ExtensionProvider, String> {
        resolve(&self.overlays, id, "overlay")
    }
    pub fn settings_page(&self, path: &str) -> Result<ExtensionProvider, String> {
        resolve(&self.settings_pages, path, "settings page")
    }
    pub(crate) fn register_overlays(
        &mut self,
        overlays: &[super::EditorOverlayDeclaration],
        owner: ExtensionProvider,
    ) -> Result<(), String> {
        for overlay in overlays {
            if self
                .overlays
                .get(&overlay.id)
                .is_some_and(|provider| *provider != Ok(owner))
            {
                return Err(format!(
                    "Editor overlay '{}' is already owned by another provider",
                    overlay.id
                ));
            }
        }
        for overlay in overlays {
            self.overlays.insert(overlay.id.clone(), Ok(owner));
        }
        Ok(())
    }

    pub fn component_editors(&self, rust_executable: bool) -> impl Iterator<Item = &str> {
        self.component_editors
            .iter()
            .filter(move |(_, provider)| {
                matches!(provider, Ok(ExtensionProvider::CoreClr))
                    || rust_executable && matches!(provider, Ok(ExtensionProvider::Rust))
            })
            .map(|(component_type, _)| component_type.as_str())
    }

    pub fn field_drawers(&self, rust_executable: bool) -> impl Iterator<Item = &str> {
        self.field_drawers
            .iter()
            .filter(move |(_, provider)| {
                matches!(provider, Ok(ExtensionProvider::CoreClr))
                    || rust_executable && matches!(provider, Ok(ExtensionProvider::Rust))
            })
            .map(|(attribute, _)| attribute.as_str())
    }
}

fn insert(
    routes: &mut BTreeMap<String, Result<ExtensionProvider, String>>,
    id: &str,
    provider: Result<ExtensionProvider, String>,
) {
    match routes.entry(id.to_owned()) {
        std::collections::btree_map::Entry::Vacant(entry) => {
            entry.insert(provider);
        }
        std::collections::btree_map::Entry::Occupied(mut entry) => {
            let _ = entry.insert(Err(format!(
                "Editor extension '{id}' has more than one declaration; its provider is ambiguous."
            )));
        }
    }
}

fn resolve(
    routes: &BTreeMap<String, Result<ExtensionProvider, String>>,
    id: &str,
    kind: &str,
) -> Result<ExtensionProvider, String> {
    routes.get(id).cloned().unwrap_or_else(|| {
        Err(format!(
            "Editor {kind} '{id}' is not registered in this session."
        ))
    })
}

#[cfg(test)]
#[path = "../tests/managed_editor/invocations/mod.rs"]
mod tests;

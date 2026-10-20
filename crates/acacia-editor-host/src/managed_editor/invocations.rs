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
}

/// Producer ownership belongs to the loaded session, not the declaration artifact.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadedEditorDeclarations {
    pub document: ManagedEditorDeclarations,
    pub invocations: ExtensionInvocations,
    pub rust_image: Option<acacia_project::native_plugins::editor_image::EditorImage>,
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
        for editor in &document.component_editors {
            insert(
                &mut invocations.component_editors,
                &editor.component_type,
                Ok(provider),
            );
        }
        Self {
            document,
            invocations,
            rust_image: None,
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
        self.invocations.coreclr |= other.invocations.coreclr;
        for (id, provider) in other.invocations.commands {
            insert(&mut self.invocations.commands, &id, provider);
        }
        for (id, provider) in other.invocations.windows {
            insert(&mut self.invocations.windows, &id, provider);
        }
        self.invocations.gizmos.extend(other.invocations.gizmos);
        for (id, provider) in other.invocations.tools {
            insert(&mut self.invocations.tools, &id, provider);
        }
        for (id, provider) in other.invocations.component_editors {
            insert(&mut self.invocations.component_editors, &id, provider);
        }
        Ok(())
    }
}

impl ExtensionInvocations {
    pub(crate) fn register_managed_windows(
        &mut self,
        windows: &[super::EditorWindowDeclaration],
    ) -> Result<(), String> {
        for window in windows {
            if self
                .windows
                .get(&window.id)
                .is_some_and(|provider| !matches!(provider, Ok(ExtensionProvider::CoreClr)))
            {
                return Err(format!(
                    "Editor window '{}' is already owned by another provider.",
                    window.id
                ));
            }
        }
        for window in windows {
            self.windows
                .insert(window.id.clone(), Ok(ExtensionProvider::CoreClr));
        }
        self.coreclr |= !windows.is_empty();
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

    /// The descriptor keys of the component types whose `ComponentEditor<T>`
    /// runs in the managed session. A Rust plugin declares its component
    /// editors as metadata only.
    pub fn managed_component_editors(&self) -> impl Iterator<Item = &str> {
        self.component_editors
            .iter()
            .filter(|(_, provider)| matches!(provider, Ok(ExtensionProvider::CoreClr)))
            .map(|(component_type, _)| component_type.as_str())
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

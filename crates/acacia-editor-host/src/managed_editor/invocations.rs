use std::collections::{BTreeMap, BTreeSet};

use acacia_script_manifest::editor::DeclarationError;

use super::ManagedEditorDeclarations;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ExtensionProvider {
    /// The managed editor session.
    CoreClr,
    /// The package editor crates linked into the editor.
    Linked,
    /// The native plugins running in the editor process, for their commands.
    Native,
}

impl ExtensionProvider {
    /// The host-defined order in which code-bearing extension providers start,
    /// receive hooks/events, and are queried.
    pub(crate) const CODE_START_ORDER: [Self; 2] = [Self::CoreClr, Self::Linked];

    /// The exact reverse of [`Self::CODE_START_ORDER`]: the order in which
    /// code-bearing extension providers stop during reload, fallback, and
    /// shutdown.
    pub(crate) const CODE_STOP_ORDER: [Self; 2] = [Self::Linked, Self::CoreClr];

    /// Tie-break rank matching [`Self::CODE_START_ORDER`] when two providers
    /// declare equal execution order.
    pub(crate) fn start_order_rank(self) -> usize {
        Self::CODE_START_ORDER
            .iter()
            .position(|provider| *provider == self)
            .unwrap_or(Self::CODE_START_ORDER.len())
    }

    /// The provider name the window state file records.
    pub(crate) fn state_name(self) -> &'static str {
        match self {
            Self::CoreClr => "CoreClr",
            Self::Linked => "Linked",
            Self::Native => "Native",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ExtensionLookupError {
    #[error("Editor extension '{id}' has more than one declaration; its provider is ambiguous.")]
    Ambiguous { id: String },

    #[error("Editor {kind} '{id}' is not registered in this session.")]
    NotRegistered { kind: &'static str, id: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProcessorInvocation {
    pub(crate) provider: ExtensionProvider,
    pub(crate) type_name: String,
    pub(crate) order: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtensionInvocations {
    coreclr: bool,
    commands: BTreeMap<String, Result<ExtensionProvider, ExtensionLookupError>>,
    windows: BTreeMap<String, Result<ExtensionProvider, ExtensionLookupError>>,
    /// The provider of each gizmo drawer, in the document's drawer order.
    gizmos: Vec<ExtensionProvider>,
    tools: BTreeMap<String, Result<ExtensionProvider, ExtensionLookupError>>,
    component_editors: BTreeMap<String, Result<ExtensionProvider, ExtensionLookupError>>,
    overlays: BTreeMap<String, Result<ExtensionProvider, ExtensionLookupError>>,
    settings_pages: BTreeMap<String, Result<ExtensionProvider, ExtensionLookupError>>,
    field_drawers: BTreeMap<String, Result<ExtensionProvider, ExtensionLookupError>>,
    build_processors: Vec<ProcessorInvocation>,
    asset_postprocessors: Vec<ProcessorInvocation>,
    graph_schemas: BTreeMap<String, Result<ExtensionProvider, ExtensionLookupError>>,
    graph_live_adapters: BTreeMap<String, Result<ExtensionProvider, ExtensionLookupError>>,
    graph_node_preview_providers: BTreeMap<String, Result<ExtensionProvider, ExtensionLookupError>>,
    asset_preview_providers: BTreeMap<String, Result<ExtensionProvider, ExtensionLookupError>>,
}

/// Producer ownership belongs to the loaded session, not the declaration artifact.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadedEditorDeclarations {
    pub document: ManagedEditorDeclarations,
    pub invocations: ExtensionInvocations,
    /// The linked package editor plugins the session runs.
    pub linked_plugins: BTreeSet<String>,
    pub(crate) linked_document: Option<ManagedEditorDeclarations>,
    pub(crate) window_state: Option<super::WindowStateRead>,
    pub(crate) window_state_warnings: Vec<String>,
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
            insert(&mut invocations.component_editors, &editor.component_type, Ok(provider));
        }
        for drawer in &document.field_drawers {
            insert(&mut invocations.field_drawers, &drawer.attribute, Ok(provider));
        }
        invocations.build_processors = document
            .build_processors
            .iter()
            .map(|processor| ProcessorInvocation {
                provider,
                type_name: processor.type_name.clone(),
                order: processor.order,
            })
            .collect();
        invocations.asset_postprocessors = document
            .asset_postprocessors
            .iter()
            .map(|processor| ProcessorInvocation {
                provider,
                type_name: processor.type_name.clone(),
                order: processor.order,
            })
            .collect();
        for schema in &document.graph_schemas {
            insert(&mut invocations.graph_schemas, &schema.domain, Ok(provider));
        }
        for adapter in &document.graph_live_adapters {
            insert(&mut invocations.graph_live_adapters, &adapter.domain, Ok(provider));
        }
        for preview in &document.graph_node_preview_providers {
            insert(
                &mut invocations.graph_node_preview_providers,
                &preview.domain,
                Ok(provider),
            );
        }
        for preview in &document.asset_preview_providers {
            insert(&mut invocations.asset_preview_providers, &preview.id, Ok(provider));
        }
        let linked_document = (provider == ExtensionProvider::Linked).then(|| document.clone());
        Self {
            document,
            invocations,
            linked_plugins: BTreeSet::new(),
            linked_document,
            window_state: None,
            window_state_warnings: Vec::new(),
        }
    }

    /// Compose `other` after `self`. Identities both documents declare are
    /// rejected before any route changes. A component editor or field drawer
    /// target routes to the provider whose declaration has the higher level.
    pub fn append(&mut self, other: Self, producer: &str, other_producer: &str) -> Result<(), DeclarationError> {
        let own_editors = self.document.component_editors.clone();
        let own_drawers = self.document.field_drawers.clone();
        self.document.append(other.document, producer, other_producer)?;
        self.linked_plugins.extend(other.linked_plugins);
        if let Some(linked) = other.linked_document {
            match &mut self.linked_document {
                Some(existing) => existing.append(linked, producer, other_producer)?,
                None => self.linked_document = Some(linked),
            }
        }
        if other.window_state.is_some() {
            self.window_state = other.window_state;
        }
        self.window_state_warnings.extend(other.window_state_warnings);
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
            self.invocations.settings_pages.entry(path).or_insert(provider);
        }
        for (id, provider) in other.invocations.tools {
            insert(&mut self.invocations.tools, &id, provider);
        }
        self.invocations
            .build_processors
            .extend(other.invocations.build_processors);
        self.invocations
            .asset_postprocessors
            .extend(other.invocations.asset_postprocessors);
        for (domain, provider) in other.invocations.graph_schemas {
            insert(&mut self.invocations.graph_schemas, &domain, provider);
        }
        for (domain, provider) in other.invocations.graph_live_adapters {
            insert(&mut self.invocations.graph_live_adapters, &domain, provider);
        }
        for (domain, provider) in other.invocations.graph_node_preview_providers {
            insert(&mut self.invocations.graph_node_preview_providers, &domain, provider);
        }
        for (id, provider) in other.invocations.asset_preview_providers {
            insert(&mut self.invocations.asset_preview_providers, &id, provider);
        }
        // The composed document keeps one entry per target; it came from
        // `other` exactly when `self` did not have it.
        for (component_type, provider) in other.invocations.component_editors {
            if self
                .document
                .component_editors
                .iter()
                .any(|entry| entry.component_type == component_type && !own_editors.contains(entry))
            {
                self.invocations.component_editors.insert(component_type, provider);
            }
        }
        for (attribute, provider) in other.invocations.field_drawers {
            if self
                .document
                .field_drawers
                .iter()
                .any(|entry| entry.attribute == attribute && !own_drawers.contains(entry))
            {
                self.invocations.field_drawers.insert(attribute, provider);
            }
        }
        Ok(())
    }
}

impl ExtensionInvocations {
    pub(crate) fn register_windows(
        &mut self,
        windows: &[super::EditorWindowDeclaration],
        owner: ExtensionProvider,
    ) -> Result<(), crate::editor_services::ExtensionServiceError> {
        for window in windows {
            if self
                .windows
                .get(&window.id)
                .is_some_and(|provider| *provider != Ok(owner))
            {
                return Err(crate::editor_services::ExtensionServiceError::WindowAlreadyOwned {
                    id: window.id.clone(),
                });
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
    pub fn command(&self, id: &str) -> Result<ExtensionProvider, ExtensionLookupError> {
        resolve(&self.commands, id, "command")
    }

    /// The commands `provider` runs. An ambiguous command is no provider's.
    pub(crate) fn commands_of(&self, provider: ExtensionProvider) -> impl Iterator<Item = &str> {
        self.commands
            .iter()
            .filter(move |(_, owner)| **owner == Ok(provider))
            .map(|(id, _)| id.as_str())
    }

    pub fn window(&self, id: &str) -> Result<ExtensionProvider, ExtensionLookupError> {
        resolve(&self.windows, id, "window")
    }

    /// The provider of each of the document's gizmo drawers, in its order.
    pub fn gizmos(&self) -> &[ExtensionProvider] {
        &self.gizmos
    }

    /// Build processors ordered by `(order, provider start rank)`, keeping each
    /// provider's declaration order for equal keys.
    pub(crate) fn ordered_build_processors(&self) -> Vec<&ProcessorInvocation> {
        ordered_processors(&self.build_processors)
    }

    /// Asset postprocessors ordered by `(order, provider start rank)`, keeping
    /// each provider's declaration order for equal keys.
    pub(crate) fn ordered_asset_postprocessors(&self) -> Vec<&ProcessorInvocation> {
        ordered_processors(&self.asset_postprocessors)
    }

    pub fn tool(&self, id: &str) -> Result<ExtensionProvider, ExtensionLookupError> {
        resolve(&self.tools, id, "tool")
    }

    pub fn component_editor(&self, component_type: &str) -> Result<ExtensionProvider, ExtensionLookupError> {
        resolve(&self.component_editors, component_type, "component editor")
    }
    pub fn field_drawer(&self, attribute: &str) -> Result<ExtensionProvider, ExtensionLookupError> {
        resolve(&self.field_drawers, attribute, "field drawer")
    }

    pub fn overlay(&self, id: &str) -> Result<ExtensionProvider, ExtensionLookupError> {
        resolve(&self.overlays, id, "overlay")
    }
    pub fn settings_page(&self, path: &str) -> Result<ExtensionProvider, ExtensionLookupError> {
        resolve(&self.settings_pages, path, "settings page")
    }

    pub fn asset_preview_provider(&self, id: &str) -> Result<ExtensionProvider, ExtensionLookupError> {
        resolve(&self.asset_preview_providers, id, "asset preview provider")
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

    /// The component editors whose provider can run: the managed session's,
    /// and those of the `executable` Rust providers.
    pub fn component_editors<'a>(&'a self, executable: &'a [ExtensionProvider]) -> impl Iterator<Item = &'a str> {
        self.component_editors
            .iter()
            .filter(move |(_, provider)| runs(provider, executable))
            .map(|(component_type, _)| component_type.as_str())
    }

    /// The graph domains whose provider can run, with that provider.
    pub fn graph_schemas<'a>(
        &'a self,
        executable: &'a [ExtensionProvider],
    ) -> impl Iterator<Item = (&'a str, ExtensionProvider)> {
        self.graph_schemas
            .iter()
            .filter(move |(_, provider)| runs(provider, executable))
            .filter_map(|(domain, provider)| Some((domain.as_str(), *provider.as_ref().ok()?)))
    }

    /// The graph live-adapter domains whose provider can run, with that provider.
    pub fn graph_live_adapters<'a>(
        &'a self,
        executable: &'a [ExtensionProvider],
    ) -> impl Iterator<Item = (&'a str, ExtensionProvider)> {
        self.graph_live_adapters
            .iter()
            .filter(move |(_, provider)| runs(provider, executable))
            .filter_map(|(domain, provider)| Some((domain.as_str(), *provider.as_ref().ok()?)))
    }

    /// The graph node-preview-provider domains whose provider can run, with that provider.
    pub fn graph_node_preview_providers<'a>(
        &'a self,
        executable: &'a [ExtensionProvider],
    ) -> impl Iterator<Item = (&'a str, ExtensionProvider)> {
        self.graph_node_preview_providers
            .iter()
            .filter(move |(_, provider)| runs(provider, executable))
            .filter_map(|(domain, provider)| Some((domain.as_str(), *provider.as_ref().ok()?)))
    }

    pub fn field_drawers<'a>(&'a self, executable: &'a [ExtensionProvider]) -> impl Iterator<Item = &'a str> {
        self.field_drawers
            .iter()
            .filter(move |(_, provider)| runs(provider, executable))
            .map(|(attribute, _)| attribute.as_str())
    }
}

fn ordered_processors(processors: &[ProcessorInvocation]) -> Vec<&ProcessorInvocation> {
    let mut ordered: Vec<&ProcessorInvocation> = processors.iter().collect();
    ordered.sort_by_key(|processor| (processor.order, processor.provider.start_order_rank()));
    ordered
}

fn runs(provider: &Result<ExtensionProvider, ExtensionLookupError>, executable: &[ExtensionProvider]) -> bool {
    match provider {
        Ok(ExtensionProvider::CoreClr) => true,
        Ok(provider) => executable.contains(provider),
        Err(_) => false,
    }
}

fn insert(
    routes: &mut BTreeMap<String, Result<ExtensionProvider, ExtensionLookupError>>,
    id: &str,
    provider: Result<ExtensionProvider, ExtensionLookupError>,
) {
    match routes.entry(id.to_owned()) {
        std::collections::btree_map::Entry::Vacant(entry) => {
            entry.insert(provider);
        }
        std::collections::btree_map::Entry::Occupied(mut entry) => {
            let _ = entry.insert(Err(ExtensionLookupError::Ambiguous { id: id.to_owned() }));
        }
    }
}

fn resolve(
    routes: &BTreeMap<String, Result<ExtensionProvider, ExtensionLookupError>>,
    id: &str,
    kind: &'static str,
) -> Result<ExtensionProvider, ExtensionLookupError> {
    routes.get(id).cloned().unwrap_or_else(|| {
        Err(ExtensionLookupError::NotRegistered {
            kind,
            id: id.to_owned(),
        })
    })
}

#[cfg(test)]
#[path = "../tests/managed_editor/invocations/mod.rs"]
mod tests;

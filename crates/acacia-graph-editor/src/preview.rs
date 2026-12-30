//! Dynamic node-preview provider registry for open graph sessions.
//!
//! Each graph domain that computes inline previews (shader textures, curve
//! summaries, ...) registers a [`GraphNodePreviewProvider`] in
//! [`GraphNodePreviewRegistry`]. This crate remains domain-free and stores no
//! GPU or rendering resources.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use acacia_graph::{GraphNodePreviewAnswer, GraphNodePreviewProvider, GraphNodePreviewRequest};

use crate::extension_hooks::PluginNodePreviewProvider;

/// Result of evaluating one inline node preview, preserving optional full
/// diagnostic detail (such as an exception stack trace) for Console reporting.
pub(crate) struct PreviewEvaluation {
    pub(crate) answer: GraphNodePreviewAnswer,
    pub(crate) detail: Option<String>,
}

#[derive(Clone)]
pub(crate) enum RegisteredPreviewProvider {
    InProcess(Arc<dyn GraphNodePreviewProvider>),
    Plugin(Arc<PluginNodePreviewProvider>),
}

impl RegisteredPreviewProvider {
    pub(crate) fn evaluate(&self, request: &GraphNodePreviewRequest) -> PreviewEvaluation {
        match self {
            Self::InProcess(provider) => PreviewEvaluation {
                answer: provider.preview(request),
                detail: None,
            },
            Self::Plugin(provider) => provider.preview_with_detail(request),
        }
    }
}

/// Dynamic registry of [`GraphNodePreviewProvider`] instances keyed by graph
/// domain. Cleared whenever the editor resets its project.
#[derive(Default)]
pub struct GraphNodePreviewRegistry {
    providers: BTreeMap<String, RegisteredPreviewProvider>,
    generation: u64,
}

impl fmt::Debug for GraphNodePreviewRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraphNodePreviewRegistry")
            .field("domains", &self.providers.keys().collect::<Vec<_>>())
            .field("generation", &self.generation)
            .finish()
    }
}

impl GraphNodePreviewRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, provider: Arc<dyn GraphNodePreviewProvider>) -> bool {
        self.generation = self.generation.wrapping_add(1);
        self.providers
            .insert(
                provider.graph_domain().to_owned(),
                RegisteredPreviewProvider::InProcess(provider),
            )
            .is_some()
    }

    pub(crate) fn register_plugin(&mut self, provider: Arc<PluginNodePreviewProvider>) -> bool {
        self.generation = self.generation.wrapping_add(1);
        self.providers
            .insert(
                provider.graph_domain().to_owned(),
                RegisteredPreviewProvider::Plugin(provider),
            )
            .is_some()
    }

    pub fn remove(&mut self, graph_domain: &str) -> bool {
        self.generation = self.generation.wrapping_add(1);
        self.providers.remove(graph_domain).is_some()
    }

    pub fn has_provider(&self, graph_domain: &str) -> bool {
        self.providers.contains_key(graph_domain)
    }

    pub(crate) fn get(&self, graph_domain: &str) -> Option<RegisteredPreviewProvider> {
        self.providers.get(graph_domain).cloned()
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    #[cfg(test)]
    pub(crate) fn evaluate(&self, graph_domain: &str, request: &GraphNodePreviewRequest) -> Option<PreviewEvaluation> {
        self.providers
            .get(graph_domain)
            .map(|provider| provider.evaluate(request))
    }

    pub fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.providers.clear();
    }

    pub fn len(&self) -> usize {
        self.providers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.providers.is_empty()
    }
}

#[cfg(test)]
#[path = "tests/preview.rs"]
mod tests;

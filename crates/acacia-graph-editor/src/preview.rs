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

/// Result of evaluating one inline node preview, preserving optional full
/// diagnostic detail (such as an exception stack trace) for Console reporting.
pub(crate) struct PreviewEvaluation {
    pub(crate) answer: GraphNodePreviewAnswer,
    pub(crate) detail: Option<String>,
}

/// Crate-internal extension for plugin preview providers that capture full
/// failure detail alongside the concise [`GraphNodePreviewAnswer`].
pub(crate) trait DetailedGraphNodePreviewProvider: GraphNodePreviewProvider {
    fn preview_with_detail(&self, request: &GraphNodePreviewRequest) -> PreviewEvaluation;
}

enum RegisteredPreviewProvider {
    Plain(Arc<dyn GraphNodePreviewProvider>),
    Detailed {
        provider: Arc<dyn GraphNodePreviewProvider>,
        detailed: Arc<dyn DetailedGraphNodePreviewProvider>,
    },
}

impl RegisteredPreviewProvider {
    fn as_provider(&self) -> Arc<dyn GraphNodePreviewProvider> {
        match self {
            Self::Plain(provider) | Self::Detailed { provider, .. } => Arc::clone(provider),
        }
    }

    fn evaluate(&self, request: &GraphNodePreviewRequest) -> PreviewEvaluation {
        match self {
            Self::Plain(provider) => PreviewEvaluation {
                answer: provider.preview(request),
                detail: None,
            },
            Self::Detailed { detailed, .. } => detailed.preview_with_detail(request),
        }
    }
}

/// Dynamic registry of [`GraphNodePreviewProvider`] instances keyed by graph
/// domain. Cleared whenever the editor resets its project.
#[derive(Default)]
pub struct GraphNodePreviewRegistry {
    providers: BTreeMap<String, RegisteredPreviewProvider>,
}

impl fmt::Debug for GraphNodePreviewRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraphNodePreviewRegistry")
            .field("domains", &self.providers.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl GraphNodePreviewRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(
        &mut self,
        provider: Arc<dyn GraphNodePreviewProvider>,
    ) -> Option<Arc<dyn GraphNodePreviewProvider>> {
        self.providers
            .insert(
                provider.graph_domain().to_owned(),
                RegisteredPreviewProvider::Plain(provider),
            )
            .map(|previous| previous.as_provider())
    }

    pub(crate) fn register_detailed<P>(&mut self, provider: Arc<P>) -> Option<Arc<dyn GraphNodePreviewProvider>>
    where
        P: DetailedGraphNodePreviewProvider + 'static,
    {
        let domain = provider.graph_domain().to_owned();
        let plain: Arc<dyn GraphNodePreviewProvider> = provider.clone();
        let detailed: Arc<dyn DetailedGraphNodePreviewProvider> = provider;
        self.providers
            .insert(
                domain,
                RegisteredPreviewProvider::Detailed {
                    provider: plain,
                    detailed,
                },
            )
            .map(|previous| previous.as_provider())
    }

    pub fn remove(&mut self, graph_domain: &str) -> Option<Arc<dyn GraphNodePreviewProvider>> {
        self.providers
            .remove(graph_domain)
            .map(|previous| previous.as_provider())
    }

    pub fn provider_for_domain(&self, graph_domain: &str) -> Option<Arc<dyn GraphNodePreviewProvider>> {
        self.providers
            .get(graph_domain)
            .map(RegisteredPreviewProvider::as_provider)
    }

    pub(crate) fn evaluate(&self, graph_domain: &str, request: &GraphNodePreviewRequest) -> Option<PreviewEvaluation> {
        self.providers
            .get(graph_domain)
            .map(|provider| provider.evaluate(request))
    }

    pub fn clear(&mut self) {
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

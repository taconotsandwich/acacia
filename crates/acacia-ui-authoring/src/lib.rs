//! The authoring surface contributed by registered engine packages.
//!
//! Optional engine packages register their UI authoring fragments through
//! [`UIAuthoringContributor`] and [`register_ui_authoring_fragment`] without
//! requiring this crate to name or link any package crate. Everything downstream
//! reads the assembled manifest and never asks which packages exist.

#![forbid(unsafe_code)]

use std::sync::{Arc, RwLock};

use acacia_ui_api::{UIAuthoringFragment, UIAuthoringManifest, UIAuthoringMergeError};
use acacia_ui_compiler::assemble_authoring_manifest;

/// A package contributor that supplies a UI authoring fragment.
pub trait UIAuthoringContributor: Send + Sync {
    /// Returns the authoring fragment contributed by this package.
    fn fragment(&self) -> UIAuthoringFragment;
}

impl<F> UIAuthoringContributor for F
where
    F: Fn() -> UIAuthoringFragment + Send + Sync,
{
    fn fragment(&self) -> UIAuthoringFragment {
        self()
    }
}

/// Collects package UI authoring fragments and merges them with the core UI
/// surface in deterministic owner order.
#[derive(Default)]
pub struct UIAuthoringRegistry {
    contributors: Vec<Arc<dyn UIAuthoringContributor>>,
}

impl UIAuthoringRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, contributor: impl UIAuthoringContributor + 'static) {
        self.contributors.push(Arc::new(contributor));
    }

    pub fn register_fragment(&mut self, provider: fn() -> UIAuthoringFragment) {
        self.register(provider);
    }

    /// Returns every registered fragment sorted deterministically by owner and
    /// schema version, deduplicating identical registrations.
    pub fn fragments(&self) -> Vec<UIAuthoringFragment> {
        let mut fragments: Vec<UIAuthoringFragment> = self
            .contributors
            .iter()
            .map(|contributor| contributor.fragment())
            .collect();
        fragments.sort_by(|left, right| {
            left.owner()
                .as_str()
                .cmp(right.owner().as_str())
                .then_with(|| left.schema_version().cmp(&right.schema_version()))
        });
        fragments.dedup();
        fragments
    }

    /// Merges the registered package fragments with the core UI surface.
    pub fn manifest(&self) -> Result<UIAuthoringManifest, UIAuthoringMergeError> {
        assemble_authoring_manifest(&self.fragments())
    }
}

static GLOBAL_REGISTRY: RwLock<Vec<Arc<dyn UIAuthoringContributor>>> = RwLock::new(Vec::new());

/// Registers a contributor with the process-wide UI authoring registry.
pub fn register_ui_authoring_contributor(contributor: impl UIAuthoringContributor + 'static) {
    let Ok(mut contributors) = GLOBAL_REGISTRY.write() else {
        return;
    };
    contributors.push(Arc::new(contributor));
}

/// Registers a fragment provider function with the process-wide UI authoring registry.
pub fn register_ui_authoring_fragment(provider: fn() -> UIAuthoringFragment) {
    register_ui_authoring_contributor(provider);
}

/// Every registered package fragment, sorted deterministically by owner.
pub fn selected_ui_authoring_fragments() -> Vec<UIAuthoringFragment> {
    let contributors = match GLOBAL_REGISTRY.read() {
        Ok(guard) => guard.clone(),
        Err(_) => return Vec::new(),
    };
    let registry = UIAuthoringRegistry { contributors };
    registry.fragments()
}

/// The manifest a document imported by this build is compiled against.
pub fn ui_authoring_manifest() -> Result<UIAuthoringManifest, UIAuthoringMergeError> {
    assemble_authoring_manifest(&selected_ui_authoring_fragments())
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

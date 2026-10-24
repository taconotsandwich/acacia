use std::{collections::BTreeSet, rc::Rc};

use acacia_script_manifest::editor::DeclarationLevel;
use acacia_script_rs::editor::{
    EditorCallback, EditorDeclaration, EDITOR_CALLBACKS, EDITOR_DECLARATIONS,
};

/// The plugins whose declarations and callbacks one session runs. An editor
/// image runs every plugin linked into it; the linked session runs only the
/// plugins its project enables.
#[derive(Clone, Debug, Default)]
pub(crate) struct PluginScope(Option<Rc<BTreeSet<String>>>);

impl PluginScope {
    pub(crate) fn only(plugins: &BTreeSet<String>) -> Self {
        Self(Some(Rc::new(plugins.clone())))
    }

    /// The level the session's declarations come from: a project image runs
    /// every plugin in it, and the linked session runs chosen package editors.
    pub(crate) fn level(&self) -> DeclarationLevel {
        match self.0 {
            None => DeclarationLevel::Project,
            Some(_) => DeclarationLevel::Package,
        }
    }

    pub(crate) fn admits(&self, plugin: &str) -> bool {
        self.0
            .as_ref()
            .is_none_or(|plugins| plugins.contains(plugin))
    }

    /// The admitted declarations, in link order.
    pub(crate) fn declarations(&self) -> impl Iterator<Item = &'static EditorDeclaration> + '_ {
        EDITOR_DECLARATIONS
            .iter()
            .filter(|entry| self.admits(entry.plugin))
    }

    /// Copies of the admitted declarations, for the document builders.
    pub(crate) fn declaration_values(&self) -> Vec<EditorDeclaration> {
        self.declarations().copied().collect()
    }

    pub(crate) fn callbacks(&self) -> impl Iterator<Item = &'static EditorCallback> + '_ {
        EDITOR_CALLBACKS
            .iter()
            .filter(|callback| self.admits(callback.plugin))
    }
}

/// Every plugin that contributes editor declarations or package documents.
pub(crate) fn linked_plugins() -> BTreeSet<&'static str> {
    EDITOR_DECLARATIONS
        .iter()
        .map(|entry| entry.plugin)
        .chain(
            crate::package_assets::EDITOR_PACKAGE_ASSETS
                .iter()
                .map(|asset| asset.plugin),
        )
        .collect()
}

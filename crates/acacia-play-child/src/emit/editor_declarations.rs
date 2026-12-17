// Share Rust attribute qualification with field descriptors and editor images.
pub use acacia_script_host::editor::document::editor_declarations_json;

/// The document a project image builds from `entries`: its own, at the
/// project level.
#[cfg(test)]
pub(crate) fn declarations_from(
    entries: &[acacia_script_host::editor::EditorDeclaration],
) -> acacia_script_manifest::editor::ManagedEditorDeclarations {
    acacia_script_host::editor::document::declarations_from(
        entries,
        acacia_script_manifest::editor::DeclarationLevel::Project,
    )
}

#[cfg(test)]
pub(crate) fn declarations_json(
    entries: &[acacia_script_host::editor::EditorDeclaration],
) -> Result<String, serde_json::Error> {
    acacia_script_host::editor::document::declarations_json(
        entries,
        acacia_script_manifest::editor::DeclarationLevel::Project,
    )
}

mod plugin {
    use acacia_script_rs::__private as script_api;

    include!("rust_fixture_plugin.rs");
}

/// The fixture plugin's declaration document, as a linked plugin's
/// declarations encode. This test binary also links a package editor
/// fixture, so the document takes only the fixture plugin's entries.
pub(super) fn document_json() -> String {
    let entries: Vec<_> = acacia_script_host::editor::EDITOR_DECLARATIONS
        .iter()
        .filter(|entry| entry.plugin == plugin::FIXTURE_PLUGIN)
        .copied()
        .collect();
    acacia_script_host::editor::document::declarations_json(
        &entries,
        acacia_script_manifest::editor::DeclarationLevel::Project,
    )
    .unwrap()
}

/// The fixture document, decoded by the shared declaration path.
pub(super) fn declarations() -> super::ManagedEditorDeclarations {
    super::parse_declarations(&document_json()).unwrap()
}

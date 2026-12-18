mod plugin {
    use acacia_script_rs::__private as script_api;

    include!("rust_fixture_plugin.rs");
}

/// The fixture plugin's declaration document, as its play image emits it.
/// This test binary also links a package editor fixture, so the document
/// takes only the fixture plugin's entries.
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

pub(super) fn declarations() -> super::ManagedEditorDeclarations {
    use super::DeclarationProducer;
    let dir = tempfile::tempdir().unwrap();
    let artifact = dir.path().join("editor-declarations.json");
    std::fs::write(&artifact, document_json()).unwrap();
    super::RustDeclarationProducer::new(artifact)
        .startup_declarations(None, None, &[], &|_| Ok(()))
        .unwrap()
}

#[path = "rust_fixture_plugin.rs"]
mod plugin;

pub(super) fn document_json() -> String {
    let dir = tempfile::tempdir().unwrap();
    let artifact = dir.path().join("editor-declarations.json");
    acacia_play_child::emit_editor_declarations(&artifact).unwrap();
    std::fs::read_to_string(artifact).unwrap()
}

pub(super) fn declarations() -> super::ManagedEditorDeclarations {
    use super::DeclarationProducer;
    let dir = tempfile::tempdir().unwrap();
    let artifact = dir.path().join("editor-declarations.json");
    acacia_play_child::emit_editor_declarations(&artifact).unwrap();
    super::RustDeclarationProducer::new(artifact)
        .startup_declarations(None, None, &|_| Ok(()))
        .unwrap()
}

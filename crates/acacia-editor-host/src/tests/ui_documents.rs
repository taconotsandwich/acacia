//! The one way a test gets a UI document: authored markup, compiled the way an
//! import compiles it, projected the way a mount projects it.

/// The bytes an import writes for `markup`, which only the viewport's
/// tests load.
#[cfg(feature = "editor-package-acacia-rendering3d")]
pub(crate) fn compiled_bytes(markup: &str) -> Vec<u8> {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[])
        .expect("the engine's own authoring surface merges");
    acacia_ui_compiler::compile_ui_document("tests/document.html", markup, &manifest)
        .unwrap_or_else(|errors| panic!("test markup must compile:\n{errors}"))
        .to_bytes()
}

/// The document a canvas mounts for `markup`.
pub(crate) fn document(markup: &str) -> acacia_ui::CompiledUiDocument {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[])
        .expect("the engine's own authoring surface merges");
    let compiled =
        acacia_ui_compiler::compile_ui_document("tests/document.html", markup, &manifest)
            .unwrap_or_else(|errors| panic!("test markup must compile:\n{errors}"));
    compiled
}

// Documents for tests, authored the way a project authors them.
//
// The runtime has no parser: a document reaches it as the compiled bytes an
// import wrote. Tests take the same path — markup in, compiled tables out,
// projected into the document a canvas mounts — so what they exercise is what
// ships.

/// Compile `markup` against the engine's authoring surface.
pub(crate) fn compile(markup: &str) -> acacia_ui_core::CompiledUiDocument {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[])
        .expect("the engine's own authoring surface merges");
    acacia_ui_compiler::compile_ui_document("tests/document.html", markup, &manifest)
        .unwrap_or_else(|errors| panic!("test markup must compile:\n{errors}"))
}

/// The bytes an import writes for `markup`.
pub(crate) fn compiled_bytes(markup: &str) -> Vec<u8> {
    compile(markup).to_bytes()
}

/// The document a canvas mounts for `markup`.
pub(crate) fn document(markup: &str) -> crate::UIDocument {
    crate::UIDocument::from_compiled(&compile(markup))
}

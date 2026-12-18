//! The one way a test gets a UI document: authored markup, compiled the way an
//! import compiles it, projected the way a mount projects it.

/// The bytes an import writes for `markup`, which only the viewport's
/// tests load.
pub fn compiled_bytes(markup: &str) -> Vec<u8> {
    let manifest =
        acacia_ui_compiler::assemble_authoring_manifest(&[]).expect("the engine's own authoring surface merges");
    acacia_ui_compiler::compile_ui_document("tests/document.html", &with_doctype(markup), &manifest)
        .unwrap_or_else(|errors| panic!("test markup must compile:\n{errors}"))
        .to_bytes()
}

/// The document a canvas mounts for `markup`.
pub fn document(markup: &str) -> acacia_ui_core::CompiledUIDocument {
    let manifest =
        acacia_ui_compiler::assemble_authoring_manifest(&[]).expect("the engine's own authoring surface merges");
    acacia_ui_compiler::compile_ui_document("tests/document.html", &with_doctype(markup), &manifest)
        .unwrap_or_else(|errors| panic!("test markup must compile:\n{errors}"))
}

/// `markup` with the doctype a page declares, unless it already declares one.
fn with_doctype(markup: &str) -> String {
    if markup.trim_start().to_ascii_lowercase().starts_with("<!doctype") {
        markup.to_owned()
    } else {
        format!("<!DOCTYPE html>{markup}")
    }
}

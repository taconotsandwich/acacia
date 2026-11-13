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
pub(crate) fn document(markup: &str) -> crate::CompiledUiDocument {
    compile(markup)
}

// Canonical style values, built the way a caller of the presentation surface
// builds them: as typed data naming a registry keyword or carrying a payload,
// never as CSS text.

/// The canonical value of the keyword `spelling`.
pub(crate) fn keyword_value(spelling: &str) -> crate::UiPropertyValue {
    crate::UiPropertyValue::new(crate::UiPropertyValueData::Keyword(
        acacia_ui_style::keyword_identity(spelling),
    ))
}

/// A canonical integer value.
pub(crate) fn integer_value(value: i64) -> crate::UiPropertyValue {
    crate::UiPropertyValue::new(crate::UiPropertyValueData::Integer(value))
}

/// A canonical number value.
pub(crate) fn number_value(value: f64) -> crate::UiPropertyValue {
    crate::UiPropertyValue::new(crate::UiPropertyValueData::Number(value))
}

/// A canonical length in logical pixels.
pub(crate) fn px_value(value: f32) -> crate::UiPropertyValue {
    length_value(acacia_ui_api::UiLengthPercentage::px(value))
}

/// A canonical length or percentage.
pub(crate) fn length_value(value: acacia_ui_api::UiLengthPercentage) -> crate::UiPropertyValue {
    crate::UiPropertyValue::new(crate::UiPropertyValueData::LengthPercentage(value))
}

/// A canonical linear RGBA color.
pub(crate) fn color_value(rgba: [f32; 4]) -> crate::UiPropertyValue {
    crate::UiPropertyValue::new(crate::UiPropertyValueData::Color(rgba))
}

mod compiled_fixture;
pub(crate) use compiled_fixture::{dom as fixture_dom, from_dom};

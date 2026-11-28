use std::cell::RefCell;
use std::collections::BTreeMap;

/// Work actually performed by the mounted UI pipeline on this thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Scaffold,
    LayoutNode(u32),
    Style(u32),
    Layout(u32),
    Shape(u32),
    Structure(u32),
    Children(u32),
    InlineKey(u32),
    Placement(u32),
    StructuralProbe(u32),
}

impl Work {
    /// The counter this work adds one to in [`take_counters`].
    pub fn counter(self) -> &'static str {
        match self {
            Work::Scaffold => "ui.scaffold",
            Work::LayoutNode(_) => "ui.layout_node",
            Work::Style(_) => "ui.style",
            Work::Layout(_) => "ui.layout",
            Work::Shape(_) => "ui.shape",
            Work::Structure(_) => "ui.structure",
            Work::Children(_) => "ui.children",
            Work::InlineKey(_) => "ui.inline_key",
            Work::Placement(_) => "ui.placement",
            Work::StructuralProbe(_) => "ui.structural_probe",
        }
    }
}

thread_local! {
    static WORK: RefCell<Vec<Work>> = const { RefCell::new(Vec::new()) };
}

pub fn record(work: Work) {
    WORK.with(|events| events.borrow_mut().push(work));
}

pub fn record_layout(state: &crate::MountedUiInstance) {
    for (index, node) in state.nodes.iter().enumerate() {
        if node
            .dirty
            .contains(acacia_ui_layout::DirtyFlags::LAYOUT_DIRTY)
        {
            record(Work::Layout(index as u32));
        }
    }
}

/// Take the work since the previous call, leaving an empty recording.
pub fn take() -> Vec<Work> {
    WORK.with(|events| std::mem::take(&mut *events.borrow_mut()))
}

/// Every work counter since the previous call, by name, leaving them at zero.
///
/// This is the one registry a measuring tool reads: one counter per kind of
/// [`Work`], named by [`Work::counter`], and the selector match attempts of
/// the style resolver. A counter that did not move is left out, so a reader
/// treats a missing name as zero.
pub fn take_counters() -> BTreeMap<&'static str, u64> {
    let mut counters = BTreeMap::new();
    for work in take() {
        *counters.entry(work.counter()).or_insert(0) += 1;
    }
    let matches = acacia_ui_style::CanonicalSelector::take_match_attempts();
    if matches > 0 {
        counters.insert("style.match_attempts", matches as u64);
    }
    counters
}

// Documents for tests, authored the way a project authors them.
//
// The runtime has no parser: a document reaches it as the compiled bytes an
// import wrote. Tests take the same path — markup in, compiled tables out,
// projected into the document a canvas mounts — so what they exercise is what
// ships.

/// Compile `markup` against the engine's authoring surface.
pub fn compile(markup: &str) -> acacia_ui_core::CompiledUiDocument {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[])
        .expect("the engine's own authoring surface merges");
    acacia_ui_compiler::compile_ui_document("tests/document.html", markup, &manifest)
        .unwrap_or_else(|errors| panic!("test markup must compile:\n{errors}"))
}

/// The bytes an import writes for `markup`.
pub fn compiled_bytes(markup: &str) -> Vec<u8> {
    compile(markup).to_bytes()
}

/// The document a canvas mounts for `markup`.
pub fn document(markup: &str) -> crate::CompiledUiDocument {
    compile(markup)
}

// Canonical style values, built the way a caller of the presentation surface
// builds them: as typed data naming a registry keyword or carrying a payload,
// never as CSS text.

/// The canonical value of the keyword `spelling`.
pub fn keyword_value(spelling: &str) -> crate::UiPropertyValue {
    crate::UiPropertyValue::new(crate::UiPropertyValueData::Keyword(
        acacia_ui_style::keyword_identity(spelling),
    ))
}

/// A canonical integer value.
pub fn integer_value(value: i64) -> crate::UiPropertyValue {
    crate::UiPropertyValue::new(crate::UiPropertyValueData::Integer(value))
}

/// A canonical number value.
pub fn number_value(value: f64) -> crate::UiPropertyValue {
    crate::UiPropertyValue::new(crate::UiPropertyValueData::Number(value))
}

/// A canonical length in logical pixels.
pub fn px_value(value: f32) -> crate::UiPropertyValue {
    length_value(acacia_ui_api::UiLengthPercentage::px(value))
}

/// A canonical length or percentage.
pub fn length_value(value: acacia_ui_api::UiLengthPercentage) -> crate::UiPropertyValue {
    crate::UiPropertyValue::new(crate::UiPropertyValueData::LengthPercentage(value))
}

/// A canonical linear RGBA color.
pub fn color_value(rgba: [f32; 4]) -> crate::UiPropertyValue {
    crate::UiPropertyValue::new(crate::UiPropertyValueData::Color(rgba))
}

mod compiled_fixture;
pub use compiled_fixture::{dom as fixture_dom, from_dom};

pub mod systems;

thread_local! {
    pub(crate) static EXTENT_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub fn take_extent_visits() -> usize {
    EXTENT_VISITS.with(|visits| visits.replace(0))
}

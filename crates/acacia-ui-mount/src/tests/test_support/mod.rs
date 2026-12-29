use std::cell::RefCell;
use std::collections::BTreeMap;

use acacia_core::Entity;
use acacia_ecs::World;

/// Work actually performed by the mounted UI pipeline on this thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Scaffold,
    LayoutNode(Entity),
    Style(Entity),
    Layout(Entity),
    Shape(Entity),
    Structure(Entity),
    Children(Entity),
    InlineKey(Entity),
    Placement(Entity),
    StructuralProbe(Entity),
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

pub fn record_layout(world: &World, state: &crate::MountedUIInstance) {
    let views = crate::ecs_dom::UIWorldViews::new(world);
    let view = views.tree(state);
    for node in view.pre_order() {
        if view.dirty(node).contains(acacia_ui_layout::DirtyFlags::LAYOUT_DIRTY) {
            record(Work::Layout(node));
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

/// Compile `markup` against the engine's authoring surface into a `NodeAsset`.
pub fn compile(markup: &str) -> acacia_node::NodeAsset {
    let manifest =
        acacia_ui_compiler::assemble_authoring_manifest(&[]).expect("the engine's own authoring surface merges");
    acacia_ui_compiler::compile_ui_document("tests/document.html", &with_doctype(markup), &manifest)
        .unwrap_or_else(|errors| panic!("test markup must compile:\n{errors}"))
}

/// Compile `markup` into its validated `UINodeDocument` representation.
pub fn compile_document(markup: &str) -> acacia_ui_core::UINodeDocument {
    let manifest =
        acacia_ui_compiler::assemble_authoring_manifest(&[]).expect("the engine's own authoring surface merges");
    acacia_ui_compiler::compile_ui_node_document("tests/document.html", &with_doctype(markup), &manifest)
        .unwrap_or_else(|errors| panic!("test markup must compile:\n{errors}"))
}

/// The bytes an import writes for `markup`.
pub fn compiled_bytes(markup: &str) -> Vec<u8> {
    compile_document(markup)
        .to_node_bytes()
        .expect("test node document encodes")
}

/// The document a canvas mounts for `markup`.
pub fn document(markup: &str) -> acacia_node::NodeAsset {
    compile(markup)
}

mod compiled_fixture;
pub use compiled_fixture::{dom as fixture_dom, from_dom};

pub mod systems;

thread_local! {
    pub(crate) static EXTENT_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static VIEW_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub fn take_extent_visits() -> usize {
    EXTENT_VISITS.with(|visits| visits.replace(0))
}

/// How often `UIWorldViews` was opened since the previous call.
pub fn take_view_builds() -> usize {
    VIEW_BUILDS.with(|builds| builds.replace(0))
}

/// Number of live dynamic UI image sources registered in `world`.
pub fn dynamic_image_source_count(world: &World) -> usize {
    world
        .get_resource::<acacia_ui_paint::UIDynamicImageSources>()
        .map_or(0, |sources| sources.len())
}

/// `markup` with the doctype a page declares, unless it already declares one.
fn with_doctype(markup: &str) -> String {
    if markup.trim_start().to_ascii_lowercase().starts_with("<!doctype") {
        markup.to_owned()
    } else {
        format!("<!DOCTYPE html>{markup}")
    }
}

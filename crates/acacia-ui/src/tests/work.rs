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

pub(crate) fn record(work: Work) {
    WORK.with(|events| events.borrow_mut().push(work));
}

pub(crate) fn record_layout(state: &crate::MountedUiInstance) {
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

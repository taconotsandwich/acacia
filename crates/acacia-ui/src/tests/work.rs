use std::cell::RefCell;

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

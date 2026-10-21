use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{structural_matches, ComputedStyle, StructuralMatches};

use super::relations::TrackedDom;
use crate::mounted::MountedUiInstance;

pub(crate) fn restyle_structural_readers(state: &mut MountedUiInstance) {
    let readers = std::mem::take(&mut state.structural_readers.pending);
    for node in readers {
        let index = node as usize;
        if !state.dom().nodes[index].is_element()
            || state.nodes[index].dirty.contains(DirtyFlags::STYLE_DIRTY)
        {
            continue;
        }
        let matches = read_matches(state, node);
        if state.nodes[index].structural_matches != matches {
            state.nodes[index].mark(DirtyFlags::STYLE_DIRTY);
        }
    }
}

pub(super) fn read_matches(state: &mut MountedUiInstance, node: u32) -> StructuralMatches {
    #[cfg(any(test, feature = "test-support"))]
    crate::test_support::record(crate::test_support::Work::StructuralProbe(node));
    let tracked = TrackedDom::new(state.view(), node);
    let matched = structural_matches(&tracked, &state.stylesheets, node);
    let reads = tracked.finish();
    state.structural_readers.replace(node, reads);
    matched
}

pub(super) fn restyle_inherited_inputs(
    state: &mut MountedUiInstance,
    node: u32,
    old: &ComputedStyle,
    new: &ComputedStyle,
) {
    let changed = acacia_ui_style::longhands()
        .iter()
        .any(|property| property.is_inherited() && property.changed(old, new));
    if changed {
        for &child in &state.dom.nodes[node as usize].children {
            state.nodes[child as usize].mark(DirtyFlags::STYLE_DIRTY);
        }
    }
}

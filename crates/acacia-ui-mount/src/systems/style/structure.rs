use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{ComputedStyle, StructuralMatches, structural_matches};

use super::relations::TrackedDom;
use crate::mounted::MountedUiInstance;

pub(crate) fn restyle_structural_readers(state: &mut MountedUiInstance) {
    let readers = std::mem::take(&mut state.structural_readers.pending);
    for node in readers {
        let Some(live) = state.view().live_node(node) else {
            continue;
        };
        if !live.node().is_element() || live.state().dirty.contains(DirtyFlags::STYLE_DIRTY) {
            continue;
        }
        let matches = read_matches(state, node);
        if let Some(mut live) = state.live_node_mut(node)
            && live.state().structural_matches != matches
        {
            live.mark_local(DirtyFlags::STYLE_DIRTY);
        }
    }
}

pub(super) fn read_matches(state: &mut MountedUiInstance, node: u32) -> StructuralMatches {
    #[cfg(any(test, feature = "test-support"))]
    crate::test_support::record(crate::test_support::Work::StructuralProbe(node));
    let tracked = TrackedDom::new(state.view());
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
        let mut slot = 0;
        while let Some(&child) = state.view().children(node).get(slot) {
            slot += 1;
            if let Some(mut live) = state.live_node_mut(child) {
                live.mark_local(DirtyFlags::STYLE_DIRTY);
            }
        }
    }
}

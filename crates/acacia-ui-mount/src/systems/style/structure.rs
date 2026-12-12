use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{ComputedStyle, Display, StructuralMatches, structural_matches};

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
    let blockification_changed = blockifies_children(old.display) != blockifies_children(new.display)
        || (old.display == Display::Contents) != (new.display == Display::Contents);
    if changed || blockification_changed {
        mark_children_style_dirty(state, node, blockification_changed);
    }
}

fn blockifies_children(display: Display) -> bool {
    matches!(
        display,
        Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
    )
}

fn mark_children_style_dirty(state: &mut MountedUiInstance, parent: u32, through_contents: bool) {
    let mut slot = 0;
    while let Some(&child) = state.view().children(parent).get(slot) {
        slot += 1;
        let is_contents = state.style(child).display == Display::Contents;
        if let Some(mut live) = state.live_node_mut(child) {
            live.mark_local(DirtyFlags::STYLE_DIRTY);
        }
        if through_contents && is_contents {
            mark_children_style_dirty(state, child, true);
        }
    }
}

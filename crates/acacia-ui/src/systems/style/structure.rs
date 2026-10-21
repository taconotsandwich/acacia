use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{structural_matches, ComputedStyle};

use crate::mounted::MountedUiInstance;

pub(crate) fn restyle_structural_readers(state: &mut MountedUiInstance) {
    for index in 0..state.node_count() {
        if !state.dom().nodes[index].is_element()
            || state.nodes[index].dirty.contains(DirtyFlags::STYLE_DIRTY)
        {
            continue;
        }
        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::record(crate::test_support::Work::StructuralProbe(index as u32));
        let matches = structural_matches(&state.view(), &state.stylesheets, index as u32);
        if state.nodes[index].structural_matches != matches {
            state.nodes[index].mark(DirtyFlags::STYLE_DIRTY);
        }
    }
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

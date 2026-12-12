use acacia_ui_api::UiPropertyId;
use acacia_ui_api::motion::UiAnimTarget;
use acacia_ui_layout::{DirtyFlags, computed_to_taffy};
use acacia_ui_style::{UiDamage, descriptor};

use crate::mounted::MountedUiInstance;

pub(super) fn apply_property_damage(state: &mut MountedUiInstance, node_idx: u32, damage: UiDamage) {
    let flags = DirtyFlags::from(damage);
    if flags.is_empty() {
        return;
    }
    let layout_update = {
        let Some(mut live) = state.live_node_mut(node_idx) else {
            return;
        };
        live.mark_local(flags);
        if flags.contains(DirtyFlags::LAYOUT_DIRTY) {
            live.mark_local(DirtyFlags::PAINT_DIRTY);
            let taffy_style = computed_to_taffy(live.style());
            Some((taffy_style, live.state().taffy_node))
        } else {
            None
        }
    };
    if let Some((taffy_style, taffy_node)) = layout_update {
        state.inline_layout.invalidate_inputs(node_idx);
        if let Some(taffy_id) = taffy_node {
            state.layout_tree.set_style(taffy_id, taffy_style);
        }
    }
}

pub(super) fn is_author_important(state: &MountedUiInstance, node_idx: u32, target: &UiAnimTarget) -> bool {
    let media = state.last_style_environment.unwrap_or_default();
    let view = state.view();
    let containers = crate::containers::Containers::stored(view);
    acacia_ui_style::has_important_author_declaration(
        &view,
        node_idx,
        &state.stylesheets,
        acacia_ui_style::StyleContext {
            media,
            containers: &containers,
            fonts: &state.font_metrics,
        },
        target.longhand(),
        target.material_property(),
    )
}

pub(super) fn restore_cascaded_longhand(state: &mut MountedUiInstance, node_idx: u32, property: UiPropertyId) {
    let Some(row) = descriptor(property) else {
        return;
    };
    let resolved = {
        let view = state.view();
        let Some(live) = view.live_node(node_idx) else {
            return;
        };
        let parent_style = live.parent().and_then(|pi| view.live_node(pi)).map(|p| p.style());
        let media = state.last_style_environment.unwrap_or_default();
        let containers = crate::containers::Containers::stored(view);
        acacia_ui_style::StyleResolver::resolve(
            &view,
            node_idx,
            parent_style,
            &state.stylesheets,
            acacia_ui_style::StyleContext {
                media,
                containers: &containers,
                fonts: &state.font_metrics,
            },
        )
    };
    let changed = {
        let Some(mut live) = state.live_node_mut(node_idx) else {
            return;
        };
        let changed = row.changed(live.style(), &resolved);
        if let Some(decl) = row.computed_declaration(&resolved) {
            row.apply(&mut live.state_mut().computed_style, &decl);
        }
        changed
    };
    if changed {
        apply_property_damage(state, node_idx, row.damage());
    }
}

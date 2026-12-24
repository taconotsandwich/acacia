use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::UIPropertyId;
use acacia_ui_api::motion::UIAnimTarget;
use acacia_ui_layout::{DirtyFlags, computed_to_taffy};
use acacia_ui_style::{UIDamage, descriptor};

use crate::components::{UIComputedStyle, UILayoutState};
use crate::ecs_dom::UIWorldViews;
use crate::mounted::MountedUIInstance;

pub(super) fn apply_property_damage(
    world: &mut World,
    state: &mut MountedUIInstance,
    node_idx: Entity,
    damage: UIDamage,
) {
    let flags = DirtyFlags::from(damage);
    if flags.is_empty() {
        return;
    }
    state.mark_local(world, node_idx, flags);
    if flags.contains(DirtyFlags::LAYOUT_DIRTY) {
        state.mark_local(world, node_idx, DirtyFlags::PAINT_DIRTY);
        let taffy_style = world
            .get::<UIComputedStyle>(node_idx)
            .map(|s| computed_to_taffy(&s.computed));
        let taffy_node = world.get::<UILayoutState>(node_idx).and_then(|l| l.taffy_node);
        state.inline_layout.invalidate_inputs(node_idx);
        if let (Some(taffy_id), Some(taffy_style)) = (taffy_node, taffy_style) {
            state.layout_tree.set_style(taffy_id, taffy_style);
        }
    }
}

pub(super) fn is_author_important(
    world: &World,
    state: &MountedUIInstance,
    node_idx: Entity,
    target: &UIAnimTarget,
) -> bool {
    let media = state.last_style_environment.unwrap_or_default();
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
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

pub(super) fn restore_cascaded_longhand(
    world: &mut World,
    state: &mut MountedUIInstance,
    node_idx: Entity,
    property: UIPropertyId,
) {
    let Some(row) = descriptor(property) else {
        return;
    };
    let resolved = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        if !view.is_live(node_idx) {
            return;
        }
        let parent_style = view.parent(node_idx).and_then(|pi| view.try_style(pi));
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
        let Some(mut style) = world.get_component_mut::<UIComputedStyle>(node_idx) else {
            return;
        };
        let changed = row.changed(&style.computed, &resolved);
        if let Some(decl) = row.computed_declaration(&resolved) {
            row.apply(&mut style.computed, &decl);
        }
        changed
    };
    if changed {
        apply_property_damage(world, state, node_idx, row.damage());
    }
}

use acacia_core::Entity;
use acacia_ecs::{Children, ComponentRef, ComponentViewMut, World};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{ComputedStyle, Display, StructuralMatches, structural_matches};

use super::relations::TrackedDom;
use crate::components::{UIComputedStyle, UILayoutState};
use crate::ecs_dom::UIWorldViews;
use crate::mounted::MountedUIInstance;

pub(crate) fn restyle_structural_readers(world: &mut World, state: &mut MountedUIInstance) {
    let readers = std::mem::take(&mut state.structural_readers.pending);
    if readers.is_empty() {
        return;
    }
    let changed: Vec<Entity> = {
        let views = UIWorldViews::new(world);
        readers
            .into_iter()
            .filter(|&node| {
                let view = views.tree(state);
                if !view.is_element(node)
                    || view
                        .layout_component(node)
                        .is_none_or(|layout| layout.dirty().contains(DirtyFlags::STYLE_DIRTY))
                {
                    return false;
                }
                let matches = read_matches(&views, state, node);
                views
                    .tree(state)
                    .style_component(node)
                    .is_some_and(|style| style.structural_matches != matches)
            })
            .collect()
    };
    for node in changed {
        state.mark_local(world, node, DirtyFlags::STYLE_DIRTY);
    }
}

pub(super) fn read_matches(views: &UIWorldViews<'_>, state: &mut MountedUIInstance, node: Entity) -> StructuralMatches {
    #[cfg(any(test, feature = "test-support"))]
    crate::test_support::record(crate::test_support::Work::StructuralProbe(node));
    let reads;
    let matched;
    {
        let tracked = TrackedDom::new(views.tree(state));
        matched = structural_matches(&tracked, &state.stylesheets, node);
        reads = tracked.finish();
    }
    state.structural_readers.replace(node, reads);
    matched
}

pub(super) fn restyle_inherited_inputs(world: &mut World, node: Entity, old: &ComputedStyle, new: &ComputedStyle) {
    let changed = acacia_ui_style::longhands()
        .iter()
        .any(|property| property.is_inherited() && property.changed(old, new));
    let blockification_changed = blockifies_children(old.display) != blockifies_children(new.display)
        || (old.display == Display::Contents) != (new.display == Display::Contents);
    if changed || blockification_changed {
        let children = world.component_view::<Children>();
        let styles = world.component_view::<UIComputedStyle>();
        let mut layouts = world.component_view_mut::<UILayoutState>();
        mark_children_style_dirty(
            children.as_ref(),
            styles.as_ref(),
            &mut layouts,
            node,
            blockification_changed,
        );
    }
}

fn blockifies_children(display: Display) -> bool {
    matches!(
        display,
        Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid
    )
}

fn mark_children_style_dirty(
    children: ComponentRef<'_, '_, Children>,
    styles: ComponentRef<'_, '_, UIComputedStyle>,
    layouts: &mut ComponentViewMut<'_, UILayoutState>,
    parent: Entity,
    through_contents: bool,
) {
    let Some(kids) = children.get(parent) else {
        return;
    };
    for &child in &kids.0 {
        let is_contents = styles
            .get(child)
            .is_some_and(|s| s.computed().display == Display::Contents);
        if let Some(mut layout) = layouts.get_mut(child) {
            layout.mark(DirtyFlags::STYLE_DIRTY);
        }
        if through_contents && is_contents {
            mark_children_style_dirty(children, styles, layouts, child, true);
        }
    }
}

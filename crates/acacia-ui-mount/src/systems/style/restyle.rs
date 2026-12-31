//! Whose style a change reaches, and nothing else.

use std::borrow::Cow;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Children, ComponentRef, ComponentViewMut, World};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{CustomProperties, MediaEnvironment, SafeArea, Viewport, condition_flip_readers};

use crate::components::{UIComputedStyle, UIElement, UILayoutState};
use crate::ecs_dom::{UIWorldViews, collect_pre_order};
use crate::mounted::MountedUIInstance;

/// Mark every descendant of `node` whose own winning declarations read one of
/// the custom properties in `changed` for restyling.
pub(super) fn restyle_custom_property_readers(
    world: &mut World,
    node: Entity,
    changed: &[&str],
    environment: &Arc<CustomProperties>,
) {
    let elements = world.component_view::<UIElement>();
    let children = world.component_view::<Children>();
    let mut styles = world.component_view_mut::<UIComputedStyle>();
    let mut layouts = world.component_view_mut::<UILayoutState>();
    restyle_custom_property_readers_in_views(
        elements.as_ref(),
        children.as_ref(),
        &mut styles,
        &mut layouts,
        node,
        changed,
        environment,
    );
}

fn restyle_custom_property_readers_in_views(
    elements: ComponentRef<'_, '_, UIElement>,
    children: ComponentRef<'_, '_, Children>,
    styles: &mut ComponentViewMut<'_, UIComputedStyle>,
    layouts: &mut ComponentViewMut<'_, UILayoutState>,
    node: Entity,
    changed: &[&str],
    environment: &Arc<CustomProperties>,
) {
    restyle_tooltip_custom_property_reader(elements, styles, layouts, node, changed, environment);
    let Some(kids) = children.get(node) else {
        return;
    };
    for &child in &kids.0 {
        let Some(mut style) = styles.get_mut(child) else {
            continue;
        };
        let dependencies = style.computed().custom_dependencies.clone();
        let inherited: Cow<'_, [&str]> = if changed.iter().any(|name| dependencies.declares(name)) {
            Cow::Owned(
                changed
                    .iter()
                    .copied()
                    .filter(|name| !dependencies.declares(name))
                    .collect(),
            )
        } else {
            Cow::Borrowed(changed)
        };
        if inherited.is_empty() {
            continue;
        }
        if inherited.iter().any(|name| dependencies.reads(name)) {
            if let Some(mut layout) = layouts.get_mut(child) {
                layout.mark(DirtyFlags::STYLE_DIRTY);
            }
            continue;
        }
        let next_env = CustomProperties::inherit_changes(&style.computed().custom_properties, environment, &inherited);
        style.set_custom_properties(next_env.clone());
        restyle_custom_property_readers_in_views(elements, children, styles, layouts, child, &inherited, &next_env);
    }
}

fn restyle_tooltip_custom_property_reader(
    elements: ComponentRef<'_, '_, UIElement>,
    styles: &mut ComponentViewMut<'_, UIComputedStyle>,
    layouts: &mut ComponentViewMut<'_, UILayoutState>,
    owner: Entity,
    changed: &[&str],
    environment: &Arc<CustomProperties>,
) {
    let Some(hint) = elements.get(owner).and_then(|el| el.tooltip_node) else {
        return;
    };
    let Some(mut style) = styles.get_mut(hint) else {
        return;
    };
    let dependencies = style.computed().custom_dependencies.clone();
    let inherited: Cow<'_, [&str]> = if changed.iter().any(|name| dependencies.declares(name)) {
        Cow::Owned(
            changed
                .iter()
                .copied()
                .filter(|name| !dependencies.declares(name))
                .collect(),
        )
    } else {
        Cow::Borrowed(changed)
    };
    if inherited.is_empty() {
        return;
    }
    if inherited.iter().any(|name| dependencies.reads(name)) {
        if let Some(mut layout) = layouts.get_mut(hint) {
            layout.mark(DirtyFlags::STYLE_DIRTY);
        }
        return;
    }
    let next_env = CustomProperties::inherit_changes(&style.computed().custom_properties, environment, &inherited);
    style.set_custom_properties(next_env);
}

/// Mark the children of an element whose computed font size changed for restyling.
pub(super) fn restyle_inherited_font_size(world: &mut World, node: Entity) {
    let children = world.component_view::<Children>();
    let mut layouts = world.component_view_mut::<UILayoutState>();
    let Some(kids) = children.get(node) else {
        return;
    };
    for &child in &kids.0 {
        if let Some(mut layout) = layouts.get_mut(child) {
            layout.mark(DirtyFlags::STYLE_DIRTY);
        }
    }
}

/// Mark everything a change of surface reaches for restyling.
pub(super) fn restyle_surface_readers(
    world: &mut World,
    state: &mut MountedUIInstance,
    previous: Option<MediaEnvironment>,
    media: MediaEnvironment,
) {
    let nodes = collect_pre_order(world, state.root());
    restyle_viewport_readers(world, &nodes, previous.map(|p| p.viewport), media.viewport);
    restyle_safe_area_readers(world, &nodes, previous.map(|p| p.safe_area), media.safe_area);
    restyle_keyboard_inset_readers(
        world,
        &nodes,
        previous.map(|p| p.keyboard_inset_bottom),
        media.keyboard_inset_bottom,
    );
    let Some(previous) = previous else {
        return;
    };
    restyle_reduced_motion_readers(world, &nodes, previous.reduced_motion, media.reduced_motion);
    restyle_text_scale_readers(world, &nodes, previous.text_scale, media.text_scale);
    let readers: Vec<Entity> = {
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        condition_flip_readers(&view, nodes.iter().copied(), &state.stylesheets, previous, media)
    };
    for node in readers {
        state.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY);
    }
}

fn restyle_viewport_readers(world: &mut World, nodes: &[Entity], previous: Option<Viewport>, viewport: Viewport) {
    let (width_changed, height_changed) = match previous {
        Some(previous) => (previous.width != viewport.width, previous.height != viewport.height),
        None => (true, true),
    };
    if !width_changed && !height_changed {
        return;
    }
    let styles = world.component_view::<UIComputedStyle>();
    let mut layouts = world.component_view_mut::<UILayoutState>();
    for &entity in nodes {
        let Some(style) = styles.get(entity) else {
            continue;
        };
        let dependencies = style.computed().unit_dependencies;
        if ((width_changed && dependencies.viewport_width()) || (height_changed && dependencies.viewport_height()))
            && let Some(mut layout) = layouts.get_mut(entity)
        {
            layout.mark(DirtyFlags::STYLE_DIRTY);
        }
    }
}

fn restyle_safe_area_readers(world: &mut World, nodes: &[Entity], previous: Option<SafeArea>, safe_area: SafeArea) {
    if previous == Some(safe_area) {
        return;
    }
    let styles = world.component_view::<UIComputedStyle>();
    let mut layouts = world.component_view_mut::<UILayoutState>();
    for &entity in nodes {
        if styles
            .get(entity)
            .is_some_and(|s| s.computed().unit_dependencies.safe_area())
            && let Some(mut layout) = layouts.get_mut(entity)
        {
            layout.mark_exactly(DirtyFlags::STYLE_DIRTY);
        }
    }
}

fn restyle_keyboard_inset_readers(world: &mut World, nodes: &[Entity], previous: Option<f32>, keyboard_inset: f32) {
    if previous == Some(keyboard_inset) {
        return;
    }
    let styles = world.component_view::<UIComputedStyle>();
    let mut layouts = world.component_view_mut::<UILayoutState>();
    for &entity in nodes {
        if styles
            .get(entity)
            .is_some_and(|s| s.computed().unit_dependencies.keyboard_inset())
            && let Some(mut layout) = layouts.get_mut(entity)
        {
            layout.mark_exactly(DirtyFlags::STYLE_DIRTY);
        }
    }
}

fn restyle_reduced_motion_readers(world: &mut World, nodes: &[Entity], previous: bool, current: bool) {
    if previous == current {
        return;
    }
    let styles = world.component_view::<UIComputedStyle>();
    let mut layouts = world.component_view_mut::<UILayoutState>();
    for &entity in nodes {
        let Some(style) = styles.get(entity) else {
            continue;
        };
        if (!style.computed().animation_name.is_empty() || acacia_ui_style::declares_movement(style.computed()))
            && let Some(mut layout) = layouts.get_mut(entity)
        {
            layout.mark(DirtyFlags::STYLE_DIRTY);
        }
    }
}

/// Mark every node for restyling once the text scale moved: the root's font
/// size starts from it and `font-size: initial` stands for it anywhere, and
/// it moves only when the reader or a script asks. A layout that already
/// carries the marks is read and left alone, since writing it would mark its
/// row changed for nothing.
fn restyle_text_scale_readers(world: &mut World, nodes: &[Entity], previous: f32, current: f32) {
    if previous == current {
        return;
    }
    let marks = DirtyFlags::STYLE_DIRTY | DirtyFlags::SEMANTICS_DIRTY;
    let mut layouts = world.component_view_mut::<UILayoutState>();
    for &entity in nodes {
        if let Some(mut layout) = layouts.get_mut(entity)
            && !layout.dirty().contains(marks)
        {
            layout.mark(DirtyFlags::STYLE_DIRTY);
        }
    }
}

/// Give every descendant of `node` the root font size and line height `rem`
/// and `rlh` now stand for, and mark the ones whose own winning declarations
/// wrote either for restyling.
pub(super) fn restyle_root_font_readers(world: &mut World, node: Entity, root_font_size: f32, root_line_height: f32) {
    let children = world.component_view::<Children>();
    let mut styles = world.component_view_mut::<UIComputedStyle>();
    let mut layouts = world.component_view_mut::<UILayoutState>();
    restyle_root_font_readers_in_views(
        children.as_ref(),
        &mut styles,
        &mut layouts,
        node,
        root_font_size,
        root_line_height,
    );
}

fn restyle_root_font_readers_in_views(
    children: ComponentRef<'_, '_, Children>,
    styles: &mut ComponentViewMut<'_, UIComputedStyle>,
    layouts: &mut ComponentViewMut<'_, UILayoutState>,
    node: Entity,
    root_font_size: f32,
    root_line_height: f32,
) {
    let Some(kids) = children.get(node) else {
        return;
    };
    for &child in &kids.0 {
        let Some(mut style) = styles.get_mut(child) else {
            continue;
        };
        style.set_root_font(root_font_size, root_line_height);
        if style.computed().unit_dependencies.root_font()
            && let Some(mut layout) = layouts.get_mut(child)
        {
            layout.mark(DirtyFlags::STYLE_DIRTY);
        }
        restyle_root_font_readers_in_views(children, styles, layouts, child, root_font_size, root_line_height);
    }
}

/// Measure `ch` and `ex` in `fonts` from now on, and mark every element that
/// measured them in other fonts for restyling.
pub(crate) fn restyle_font_metric_readers(
    world: &mut World,
    state: &mut MountedUIInstance,
    fonts: &acacia_text::FontMetricsSource,
) {
    if state.font_metrics.same_fonts(fonts) {
        return;
    }
    state.font_metrics = fonts.clone();
    // A field clips its text to a line as tall as its font says.
    state.marks.restacked();
    let nodes = collect_pre_order(world, state.root());
    let styles = world.component_view::<UIComputedStyle>();
    let mut layouts = world.component_view_mut::<UILayoutState>();
    for entity in nodes {
        if styles
            .get(entity)
            .is_some_and(|s| s.computed().unit_dependencies.font_metrics())
            && let Some(mut layout) = layouts.get_mut(entity)
        {
            layout.mark(DirtyFlags::STYLE_DIRTY);
        }
    }
}

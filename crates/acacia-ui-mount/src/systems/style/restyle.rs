//! Whose style a change reaches, and nothing else.
//!
//! A value an element inherits -- a custom property, a font size, the surface
//! the document is shown on -- changes what the elements under it resolve to
//! without changing anything they wrote. These walks find exactly those
//! elements: each carries the change down only as far as it is still inherited,
//! and stops where an element states its own answer to the same question. What
//! they mark is the same flag every other restyle uses, so the resolve pass
//! does not learn where the work came from.

use std::borrow::Cow;

use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{MediaEnvironment, SafeArea, Viewport, condition_flip_readers};

use crate::mounted::MountedUiInstance;

/// Mark every descendant of `node` whose own winning declarations read one of
/// the custom properties in `changed` for restyling.
///
/// The walk carries a name past an element only while that element inherits
/// it: an element that declares the name itself gives its whole subtree its
/// own value, which the change above never reached.
pub(super) fn restyle_custom_property_readers(
    state: &mut MountedUiInstance,
    node: u32,
    changed: &[&str],
    environment: &std::sync::Arc<acacia_ui_style::CustomProperties>,
) {
    restyle_tooltip_custom_property_reader(state, node, changed, environment);
    let mut slot = 0;
    while let Some(&child) = state.view().children(node).get(slot) {
        slot += 1;
        let Some(mut live) = state.live_node_mut(child) else {
            continue;
        };
        let dependencies = live.style().custom_dependencies.clone();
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
            live.mark_local(DirtyFlags::STYLE_DIRTY);
            continue;
        }
        let next_env = acacia_ui_style::CustomProperties::inherit_changes(
            &live.style().custom_properties,
            environment,
            &inherited,
        );
        live.state_mut().computed_style.custom_properties = next_env.clone();
        restyle_custom_property_readers(state, child, &inherited, &next_env);
    }
}

fn restyle_tooltip_custom_property_reader(
    state: &mut MountedUiInstance,
    owner: u32,
    changed: &[&str],
    environment: &std::sync::Arc<acacia_ui_style::CustomProperties>,
) {
    let Some(hint) = state.view().live_node(owner).and_then(|live| live.state().tooltip_node) else {
        return;
    };
    let Some(mut live) = state.live_node_mut(hint) else {
        return;
    };
    let dependencies = live.style().custom_dependencies.clone();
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
        live.mark_local(DirtyFlags::STYLE_DIRTY);
        return;
    }
    let next_env =
        acacia_ui_style::CustomProperties::inherit_changes(&live.style().custom_properties, environment, &inherited);
    live.state_mut().computed_style.custom_properties = next_env;
}

/// Mark the children of an element whose computed font size changed for
/// restyling.
///
/// A child that sets no font size of its own inherits this one, and the `em`
/// lengths in its declarations were measured against it. Recomputing the child
/// says whether its own font size changed in turn, which is what carries the
/// walk further down: a child that pins its font size stops it.
pub(super) fn restyle_inherited_font_size(state: &mut MountedUiInstance, node: u32) {
    let mut slot = 0;
    while let Some(&child) = state.view().children(node).get(slot) {
        slot += 1;
        if let Some(mut live) = state.live_node_mut(child) {
            live.mark_local(DirtyFlags::STYLE_DIRTY);
        }
    }
}

/// Mark everything a change of surface reaches for restyling.
///
/// Three things are written against the surface rather than against an
/// element: a viewport-relative length, which is a hundredth of a dimension
/// that may have moved, a safe-area environment value, which is a strip the
/// platform may have started or stopped drawing over, and a media condition,
/// which decides whether a rule reaches the elements it matches at all. Each
/// is asked separately, because a surface rarely moves in more than one way at
/// once.
pub(super) fn restyle_surface_readers(
    state: &mut MountedUiInstance,
    previous: Option<MediaEnvironment>,
    media: MediaEnvironment,
) {
    restyle_viewport_readers(state, previous.map(|previous| previous.viewport), media.viewport);
    restyle_safe_area_readers(state, previous.map(|previous| previous.safe_area), media.safe_area);
    restyle_keyboard_inset_readers(
        state,
        previous.map(|previous| previous.keyboard_inset_bottom),
        media.keyboard_inset_bottom,
    );
    // A canvas that was never resolved against any surface is being read in
    // full already, so which conditions flipped is not a question yet.
    let Some(previous) = previous else {
        return;
    };
    restyle_reduced_motion_readers(state, previous.reduced_motion, media.reduced_motion);
    let readers = condition_flip_readers(
        &state.view(),
        state.live_nodes().map(|node| node.index()),
        &state.stylesheets,
        previous,
        media,
    );
    // A rule that started or stopped applying changes what the elements it
    // matches inherit down, so each is marked the way any other style change
    // on that element is.
    for node in readers {
        if let Some(mut live) = state.live_node_mut(node) {
            live.mark_dirty(DirtyFlags::STYLE_DIRTY);
        }
    }
}

/// Mark every element that measured a length against a viewport dimension
/// that changed for restyling.
///
/// A viewport unit says nothing about where its element sits, so this is a
/// pass over the document rather than a walk down it, and each axis is asked
/// separately: a window that grew only wider leaves the `vh` lengths alone.
/// A canvas that had no viewport yet has both axes to answer for.
fn restyle_viewport_readers(state: &mut MountedUiInstance, previous: Option<Viewport>, viewport: Viewport) {
    let (width_changed, height_changed) = match previous {
        Some(previous) => (previous.width != viewport.width, previous.height != viewport.height),
        None => (true, true),
    };
    if !width_changed && !height_changed {
        return;
    }
    state.for_each_live_node_mut(|mut node| {
        let dependencies = node.style().unit_dependencies;
        if (width_changed && dependencies.viewport_width()) || (height_changed && dependencies.viewport_height()) {
            node.mark_local(DirtyFlags::STYLE_DIRTY);
        }
    });
}

/// Mark every element that read a safe-area inset for restyling when the
/// surface reports different ones.
///
/// The four insets arrive in one report from the platform, so they are asked
/// about together: an element that read any of them is read again when any of
/// them moves, which is a single pass over the document rather than a walk down
/// it, because an `env()` says nothing about where its element sits.
fn restyle_safe_area_readers(state: &mut MountedUiInstance, previous: Option<SafeArea>, safe_area: SafeArea) {
    if previous == Some(safe_area) {
        return;
    }
    state.for_each_live_node_mut(|mut node| {
        if node.style().unit_dependencies.safe_area() {
            node.state_mut().dirty |= DirtyFlags::STYLE_DIRTY;
        }
    });
}

fn restyle_keyboard_inset_readers(state: &mut MountedUiInstance, previous: Option<f32>, keyboard_inset: f32) {
    if previous == Some(keyboard_inset) {
        return;
    }
    state.for_each_live_node_mut(|mut node| {
        if node.style().unit_dependencies.keyboard_inset() {
            node.state_mut().dirty |= DirtyFlags::STYLE_DIRTY;
        }
    });
}

/// Mark elements declaring animations or transitions for restyling when the
/// user's reduced-motion preference flips.
fn restyle_reduced_motion_readers(state: &mut MountedUiInstance, previous: bool, current: bool) {
    if previous == current {
        return;
    }
    state.for_each_live_node_mut(|mut node| {
        if !node.style().animation_name.is_empty() || acacia_ui_style::declares_movement(node.style()) {
            node.mark_local(DirtyFlags::STYLE_DIRTY);
        }
    });
}

/// Give every descendant of `node` the root font size and line height `rem`
/// and `rlh` now stand for, and mark the ones whose own winning declarations
/// wrote either for restyling.
///
/// The root's font size and line height are document-wide: an element holds
/// them to resolve the `rem` and `rlh` lengths written on it, so the values
/// are carried down to all of them while only the elements that used them are
/// read again.
pub(super) fn restyle_root_font_readers(
    state: &mut MountedUiInstance,
    node: u32,
    root_font_size: f32,
    root_line_height: f32,
) {
    let mut slot = 0;
    while let Some(&child) = state.view().children(node).get(slot) {
        slot += 1;
        let Some(mut live) = state.live_node_mut(child) else {
            continue;
        };
        let reads_root = {
            let style = &mut live.state_mut().computed_style;
            style.root_font_size = root_font_size;
            style.root_line_height = root_line_height;
            style.unit_dependencies.root_font()
        };
        if reads_root {
            live.mark_local(DirtyFlags::STYLE_DIRTY);
        }
        restyle_root_font_readers(state, child, root_font_size, root_line_height);
    }
}

/// Measure `ch` and `ex` in `fonts` from now on, and mark every element that
/// measured them in other fonts for restyling.
///
/// Which fonts are available says nothing about where an element sits, so
/// this is a pass over the document rather than a walk down it.
pub(crate) fn restyle_font_metric_readers(state: &mut MountedUiInstance, fonts: &acacia_ui_text::FontMetricsSource) {
    if state.font_metrics.same_fonts(fonts) {
        return;
    }
    state.font_metrics = fonts.clone();
    state.for_each_live_node_mut(|mut node| {
        if node.style().unit_dependencies.font_metrics() {
            node.mark_local(DirtyFlags::STYLE_DIRTY);
        }
    });
}

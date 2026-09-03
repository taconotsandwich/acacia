use std::borrow::Cow;

use acacia_app::Time;
use acacia_ecs::{Resource, World};
use acacia_loader::AssetServer;
use acacia_ui_layout::{computed_to_taffy, DirtyFlags};
use acacia_ui_style::{
    condition_flip_readers, damage_between, descriptor, Display, HoverKind, MediaEnvironment,
    PointerKind, SafeArea, StyleContext, StyleResolver, UiDamage, Viewport,
};

use crate::containers::Containers;
use crate::css_loader::CascadingStyleSheets;
use crate::dom::DomTree;
use crate::mounted::{MountedNode, MountedUiInstance, UiDocumentStore};
use crate::transition;

/// What the surface reports about how a document is being read, beyond the box
/// it is laid out in: how it is pointed at, and whether less motion was asked
/// for.
///
/// No window system this engine runs on answers all of it, and none answers
/// any of it the same way, so it is stated once here and every canvas reads
/// the same answer. The defaults are the ones CSS states for a surface that
/// says nothing: a fine pointer that can hover, and motion as authored.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct UiMediaPreferences {
    /// What the reader points with.
    pub pointer: PointerKind,
    /// Whether the reader can hover.
    pub hover: HoverKind,
    /// Whether the reader asked for less motion.
    pub reduced_motion: bool,
}

impl Resource for UiMediaPreferences {}

#[derive(Default)]
pub(crate) struct UiTransitionScratch {
    pub(crate) empty_nodes: Vec<u32>,
}

impl Resource for UiTransitionScratch {}

fn drain_vec_preserving_capacity<T>(source: &mut Vec<T>) -> Vec<T> {
    let mut drained = Vec::with_capacity(source.len());
    drained.append(source);
    drained
}

// ---------------------------------------------------------------------------
// External stylesheet loading: request `.css` assets referenced by `<link>`
// tags, then restyle the canvas once they arrive.
//
// Rendering is intentionally progressive: the document renders with its inline
// stylesheets first, then restyles when external sheets finish loading (no
// FOUC-blocking wait). External sheets are appended after all inline sheets so
// they take precedence in the cascade.
// ---------------------------------------------------------------------------

/// Request `CascadingStyleSheets` loads for any pending css keys on each canvas.
pub fn ui_css_load_system(world: &mut World) {
    let resources = world.resources();
    let Some(server) = resources.borrow::<AssetServer>() else {
        return;
    };
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };

    for (_entity, state) in store.iter_mut() {
        if state.pending_css_keys.is_empty() {
            continue;
        }
        let pending = drain_vec_preserving_capacity(&mut state.pending_css_keys);
        for key in pending {
            let order = state
                .external_css_keys
                .iter()
                .position(|external_key| external_key == &key)
                .unwrap_or(state.external_stylesheets.len());
            if order == state.external_stylesheets.len() {
                state.external_stylesheets.push(None);
            }
            match server.load_key::<CascadingStyleSheets>(&key) {
                Ok(handle) => {
                    state.css_asset_orders.insert(handle.id(), order);
                    state.css_handles.push(handle);
                }
                Err(err) => {
                    tracing::warn!("failed to load external stylesheet '{key}': {err}");
                }
            }
        }
    }
}

/// Poll requested external stylesheet handles; append loaded sheets to the
/// canvas (after inline sheets) and mark the tree STYLE_DIRTY so styles
/// re-resolve. Loaded handles remain bound so reload events can replace their
/// mounted clone; failed or missing handles are dropped and any mounted clone
/// is removed from the cascade.
pub fn ui_css_restyle_system(world: &mut World) {
    let reloaded_assets = super::canvas_sync::reloaded_asset_ids(world);
    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        return;
    };

    for (_entity, state) in store.iter_mut() {
        if state.css_handles.is_empty() {
            continue;
        }

        let mut restyled = false;
        let mut i = 0;
        while i < state.css_handles.len() {
            match state.css_handles[i].state() {
                acacia_loader::HandleState::Loaded => {
                    let id = state.css_handles[i].id();
                    let order = match state.css_asset_orders.get(&id).copied() {
                        Some(order) => order,
                        None => {
                            let order = state.external_stylesheets.len();
                            state.external_stylesheets.push(None);
                            state.css_asset_orders.insert(id, order);
                            order
                        }
                    };
                    if state.external_stylesheets[order].is_none() || reloaded_assets.contains(&id)
                    {
                        if let Some(sheet) = state.css_handles[i].get() {
                            state.external_stylesheets[order] = Some(sheet.stylesheet.clone());
                            restyled = true;
                        }
                    }
                    // Keep the handle: its shared asset slot is updated by hot
                    // reload, and the event above tells us when to refresh the
                    // cloned stylesheet mounted in this canvas.
                    i += 1;
                }
                acacia_loader::HandleState::Failed | acacia_loader::HandleState::Missing => {
                    let id = state.css_handles[i].id();
                    let error = state.css_handles[i]
                        .error()
                        .map(|e| e.to_string())
                        .unwrap_or_else(|| "unknown error".to_string());
                    tracing::warn!("external stylesheet failed to load: {error}");
                    state.css_handles.swap_remove(i);
                    if let Some(order) = state.css_asset_orders.remove(&id) {
                        if state
                            .external_stylesheets
                            .get(order)
                            .is_some_and(Option::is_some)
                        {
                            state.external_stylesheets[order] = None;
                            restyled = true;
                        }
                    }
                }
                _ => i += 1,
            }
        }

        if restyled {
            state.stylesheets.truncate(state.inline_stylesheet_count);
            state.stylesheets.extend(
                state
                    .external_stylesheets
                    .iter()
                    .filter_map(|sheet| sheet.as_ref().cloned()),
            );
            let root = state.root();
            state.mark_dirty(root, DirtyFlags::STYLE_DIRTY);
        }
    }
}

// ---------------------------------------------------------------------------
// Style resolution: cascade CSS rules onto dirty nodes
// ---------------------------------------------------------------------------

pub fn ui_style_resolution_system(world: &mut World) {
    let time_secs = world.get_resource::<Time>().map_or(0.0, |t| t.total_secs());
    let preferences = world
        .get_resource::<UiMediaPreferences>()
        .map_or_else(UiMediaPreferences::default, |preferences| *preferences);
    let frame_context = super::ui_frame_context(world);

    let resources = world.resources();
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    for (_entity, state) in store.iter_mut() {
        // A canvas whose viewport is not known yet is laid out in nothing, and
        // hundredths of nothing are nothing. The size is recorded either way,
        // so the values that read it are resolved again once it is known.
        let media = media_for_canvas(state, &frame_context, preferences);
        resolve_styles_for_canvas(state, media, time_secs);
    }
}

/// The surface a canvas's conditions and viewport units are answered against.
///
/// A canvas whose viewport is not known yet is laid out in nothing, and
/// hundredths of nothing are nothing. The size is recorded either way, so the
/// values that read it are resolved again once it is known.
pub(crate) fn media_for_canvas(
    state: &MountedUiInstance,
    frame_context: &super::UiFrameContext,
    preferences: UiMediaPreferences,
) -> MediaEnvironment {
    let (width, height) = super::layout::canvas_size(state, frame_context).unwrap_or((0.0, 0.0));
    MediaEnvironment {
        viewport: Viewport { width, height },
        // What the platform draws over is a fact about the window, so a canvas
        // is answered with the insets of the one it is drawn on.
        safe_area: frame_context.window_safe_area(state.target_window),
        // A window's scale factor is how many physical pixels it draws per
        // layout pixel, which is what `resolution` asks for.
        resolution: frame_context.window_scale(state.target_window),
        pointer: preferences.pointer,
        hover: preferences.hover,
        reduced_motion: preferences.reduced_motion,
    }
}

pub(crate) fn resolve_styles_for_canvas(
    state: &mut MountedUiInstance,
    media: MediaEnvironment,
    time_secs: f64,
) {
    if state.last_style_environment != Some(media) {
        let previous = state.last_style_environment.replace(media);
        restyle_surface_readers(state, previous, media);
    }
    let node_count = state.node_count();
    for i in 0..node_count {
        let idx = i as u32;
        if !state.nodes[i].dirty.intersects(DirtyFlags::STYLE_DIRTY) {
            continue;
        }

        let old_style = state.nodes[i].computed_style.clone();

        let parent_style = state.dom().nodes[i]
            .parent
            .map(|pi| state.nodes[pi as usize].computed_style.clone());

        let mut computed = if state.dom().nodes[i].is_text() {
            parent_style
                .as_ref()
                .map(acacia_ui_style::ComputedStyle::inherited_from)
                .unwrap_or_default()
        } else {
            let (computed, refused) = {
                let containers = Containers::stored(state.dom(), &state.nodes);
                StyleResolver::resolve_with_diagnostics(
                    &state.view(),
                    idx,
                    parent_style.as_ref(),
                    &state.stylesheets,
                    StyleContext {
                        media,
                        containers: &containers,
                    },
                )
            };
            // A winning declaration the cascade cannot read leaves its longhand
            // at the value it inherited. Say so: a runtime override that never
            // takes effect is otherwise indistinguishable from one that did.
            for diagnostic in &refused {
                tracing::warn!(
                    target: "acacia_ui::css",
                    node = idx,
                    "refused style value: {diagnostic}"
                );
            }
            computed
        };

        // A closed runtime gate is not a style anyone wrote: it is the
        // instance's own answer to whether the element is showing, and it wins
        // over what the cascade resolved. Saying it as `display: none` is what
        // makes one gate enough -- layout, paint, hit-testing and semantics
        // already read `display`, so none of them learns about the gate -- and
        // it is what the damage below costs the frame.
        if !state.nodes[i].visible {
            computed.display = Display::None;
        }

        // Detect transitions before overwriting the style.
        if !computed.transition.is_empty() {
            let existing = state.transitions.entry(idx).or_default();
            transition::detect_transitions(&old_style, &computed, existing, time_secs);
        }

        // A custom property that stands for something new reaches an element
        // only through the environment it inherits, so restyle the descendants
        // whose own declarations read it and leave the rest of the subtree
        // alone.
        let changed = old_style
            .custom_properties
            .difference(&computed.custom_properties);
        if !changed.is_empty() {
            let (dom, nodes) = state.split_mut();
            restyle_custom_property_readers(dom, nodes, idx, &changed);
        }

        // A box that became a query container, stopped being one, or answers
        // to a different name is a different answer to every query written
        // under it, so the subtree is asked again. What it answers with is the
        // box a layout measures, which the damage of these longhands asks for.
        if old_style.container_type != computed.container_type
            || old_style.container_name != computed.container_name
        {
            state.mark_dirty(idx, DirtyFlags::STYLE_DIRTY);
        }

        // A font size that changed is inherited by the elements under it, and
        // is what their `em` lengths measure against, so they are read again.
        // How far the change carries is their own answer to the same question:
        // an element that pins its font size ends the walk there.
        if old_style.font_size != computed.font_size {
            let (dom, nodes) = state.split_mut();
            restyle_inherited_font_size(dom, nodes, idx);
        }
        // The root's font size is what every `rem` in the document stands for.
        // It reaches an element by inheritance rather than by its own
        // declarations, so it is carried down as it is and only the elements
        // that wrote `rem` have anything to recompute.
        if old_style.root_font_size != computed.root_font_size {
            let root_font_size = computed.root_font_size;
            let (dom, nodes) = state.split_mut();
            restyle_root_font_size_readers(dom, nodes, idx, root_font_size);
        }

        // Rebuild only what the change actually costs: every longhand states
        // its own damage on its registry row.
        let damage = damage_between(&old_style, &computed);
        state.nodes[i].computed_style = computed;
        state.nodes[i].dirty.remove(DirtyFlags::STYLE_DIRTY);
        state.nodes[i].mark(DirtyFlags::from(damage));

        let taffy_style = computed_to_taffy(&state.nodes[i].computed_style);
        if let Some(taffy_id) = state.nodes[i].taffy_node {
            state.layout_tree.set_style(taffy_id, taffy_style);
        }
    }
}

/// Mark every descendant of `node` whose own winning declarations read one of
/// the custom properties in `changed` for restyling.
///
/// The walk carries a name past an element only while that element inherits
/// it: an element that declares the name itself gives its whole subtree its
/// own value, which the change above never reached.
fn restyle_custom_property_readers(
    dom: &DomTree,
    nodes: &mut [MountedNode],
    node: u32,
    changed: &[&str],
) {
    let mut slot = 0;
    while slot < dom.nodes[node as usize].children.len() {
        let child = dom.nodes[node as usize].children[slot];
        slot += 1;
        let dependencies = nodes[child as usize]
            .computed_style
            .custom_dependencies
            .clone();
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
            nodes[child as usize].mark(DirtyFlags::STYLE_DIRTY);
        }
        restyle_custom_property_readers(dom, nodes, child, &inherited);
    }
}

/// Mark the children of an element whose computed font size changed for
/// restyling.
///
/// A child that sets no font size of its own inherits this one, and the `em`
/// lengths in its declarations were measured against it. Recomputing the child
/// says whether its own font size changed in turn, which is what carries the
/// walk further down: a child that pins its font size stops it.
fn restyle_inherited_font_size(dom: &DomTree, nodes: &mut [MountedNode], node: u32) {
    for &child in &dom.nodes[node as usize].children {
        nodes[child as usize].mark(DirtyFlags::STYLE_DIRTY);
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
fn restyle_surface_readers(
    state: &mut MountedUiInstance,
    previous: Option<MediaEnvironment>,
    media: MediaEnvironment,
) {
    restyle_viewport_readers(
        &mut state.nodes,
        previous.map(|previous| previous.viewport),
        media.viewport,
    );
    restyle_safe_area_readers(
        &mut state.nodes,
        previous.map(|previous| previous.safe_area),
        media.safe_area,
    );
    // A canvas that was never resolved against any surface is being read in
    // full already, so which conditions flipped is not a question yet.
    let Some(previous) = previous else {
        return;
    };
    let readers = condition_flip_readers(
        &state.view(),
        state.node_count() as u32,
        &state.stylesheets,
        previous,
        media,
    );
    // A rule that started or stopped applying changes what the elements it
    // matches inherit down, so each is marked the way any other style change
    // on that element is.
    for node in readers {
        state.mark_dirty(node, DirtyFlags::STYLE_DIRTY);
    }
}

/// Mark every element that measured a length against a viewport dimension
/// that changed for restyling.
///
/// A viewport unit says nothing about where its element sits, so this is a
/// pass over the document rather than a walk down it, and each axis is asked
/// separately: a window that grew only wider leaves the `vh` lengths alone.
/// A canvas that had no viewport yet has both axes to answer for.
fn restyle_viewport_readers(
    nodes: &mut [MountedNode],
    previous: Option<Viewport>,
    viewport: Viewport,
) {
    let (width_changed, height_changed) = match previous {
        Some(previous) => (
            previous.width != viewport.width,
            previous.height != viewport.height,
        ),
        None => (true, true),
    };
    if !width_changed && !height_changed {
        return;
    }
    for node in nodes.iter_mut() {
        let dependencies = node.computed_style.unit_dependencies;
        if (width_changed && dependencies.viewport_width())
            || (height_changed && dependencies.viewport_height())
        {
            node.mark(DirtyFlags::STYLE_DIRTY);
        }
    }
}

/// Mark every element that read a safe-area inset for restyling when the
/// surface reports different ones.
///
/// The four insets arrive in one report from the platform, so they are asked
/// about together: an element that read any of them is read again when any of
/// them moves, which is a single pass over the document rather than a walk down
/// it, because an `env()` says nothing about where its element sits.
fn restyle_safe_area_readers(
    nodes: &mut [MountedNode],
    previous: Option<SafeArea>,
    safe_area: SafeArea,
) {
    if previous == Some(safe_area) {
        return;
    }
    for node in nodes.iter_mut() {
        if node.computed_style.unit_dependencies.safe_area() {
            node.dirty |= DirtyFlags::STYLE_DIRTY;
        }
    }
}

/// Give every descendant of `node` the root font size `rem` now stands for,
/// and mark the ones whose own winning declarations wrote `rem` for restyling.
///
/// The root's font size is document-wide: an element holds it to resolve the
/// `rem` lengths written on it, so the value is carried down to all of them
/// while only the elements that used it are read again.
fn restyle_root_font_size_readers(
    dom: &DomTree,
    nodes: &mut [MountedNode],
    node: u32,
    root_font_size: f32,
) {
    let mut slot = 0;
    while slot < dom.nodes[node as usize].children.len() {
        let child = dom.nodes[node as usize].children[slot];
        slot += 1;
        let reads_root = {
            let style = &mut nodes[child as usize].computed_style;
            style.root_font_size = root_font_size;
            style.unit_dependencies.root_font()
        };
        if reads_root {
            nodes[child as usize].mark(DirtyFlags::STYLE_DIRTY);
        }
        restyle_root_font_size_readers(dom, nodes, child, root_font_size);
    }
}

// ---------------------------------------------------------------------------
// Transition tick: advance active CSS transitions each frame
// ---------------------------------------------------------------------------

pub fn ui_transition_system(world: &mut World) {
    let time_secs = world.get_resource::<Time>().map_or(0.0, |t| t.total_secs());
    let mut scratch = world
        .remove_resource::<UiTransitionScratch>()
        .unwrap_or_default();

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        world.insert_resource(scratch);
        return;
    };

    for (_entity, state) in store.iter_mut() {
        scratch.empty_nodes.clear();
        tick_transitions_for_canvas(state, time_secs, &mut scratch.empty_nodes);
    }

    world.insert_resource(scratch);
}

pub(super) fn tick_transitions_for_canvas(
    state: &mut MountedUiInstance,
    time_secs: f64,
    empty_nodes: &mut Vec<u32>,
) {
    empty_nodes.clear();
    let MountedUiInstance {
        nodes,
        transitions,
        layout_tree,
        compositor_opacity,
        ..
    } = state;
    for (&node_idx, transitions) in transitions.iter_mut() {
        let node = match nodes.get_mut(node_idx as usize) {
            Some(node) => node,
            None => {
                empty_nodes.push(node_idx);
                continue;
            }
        };

        let mut any_layout = false;
        let mut any_paint = false;
        // Track whether a compositor-promoted opacity transition completed
        // this frame so we can bake the final value back into the cache.
        let mut compositor_opacity_completed = false;

        transitions.retain(|ts| {
            let Some(row) = descriptor(ts.property) else {
                return false;
            };
            let elapsed = (time_secs - ts.start_time_secs) as f32;
            let raw_t = (elapsed / ts.duration_secs).clamp(0.0, 1.0);
            let eased_t = transition::apply_easing(ts.timing_function, raw_t);
            let value = transition::interpolate(&ts.start_value, &ts.end_value, eased_t);

            // Compositor layer promotion: a promoted property updates a
            // separate multiplier instead of dirtying the paint cache.
            if row.damage().contains(UiDamage::COMPOSITE) {
                if let transition::AnimatableValue::Float(v) = &value {
                    if raw_t < 1.0 {
                        // Mid-transition: store the interpolated opacity
                        // without marking the node dirty.
                        compositor_opacity.insert(node_idx, *v);
                        // Still apply to computed_style so reads reflect
                        // the current value, but do NOT mark paint dirty.
                        row.set_animatable_value(&mut node.computed_style, &value);
                        return true; // keep transition alive
                    }
                    // Transition complete: apply final value and schedule
                    // a repaint so the geometry cache bakes the final
                    // opacity into the instances.
                    row.set_animatable_value(&mut node.computed_style, &value);
                    compositor_opacity_completed = true;
                    return false; // remove transition
                }
            }

            row.set_animatable_value(&mut node.computed_style, &value);

            // An interpolated value costs exactly what its own row declares;
            // a layout rebuild repaints on its own.
            any_layout |= row.damage().contains(UiDamage::LAYOUT);
            any_paint |= row.damage().contains(UiDamage::PAINT);

            // Keep the transition if not yet complete.
            raw_t < 1.0
        });

        if compositor_opacity_completed {
            compositor_opacity.remove(&node_idx);
            any_paint = true;
        }

        if any_paint {
            node.mark(DirtyFlags::PAINT_DIRTY);
        }
        if any_layout {
            node.mark(DirtyFlags::LAYOUT_DIRTY);
            // Also update the taffy style so layout reflects the
            // interpolated value.
            let taffy_style = computed_to_taffy(&node.computed_style);
            if let Some(taffy_id) = node.taffy_node {
                layout_tree.set_style(taffy_id, taffy_style);
            }
        }

        if transitions.is_empty() {
            empty_nodes.push(node_idx);
        }
    }

    for idx in empty_nodes.drain(..) {
        transitions.remove(&idx);
    }
}

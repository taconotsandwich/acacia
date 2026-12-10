mod relations;
mod restyle;
mod structure;
pub(crate) use relations::RelationIndex;
pub(crate) use structure::restyle_structural_readers;

use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_core::{ClockId, Entity};
use acacia_ecs::{Resource, World};
use acacia_loader::AssetServer;
use acacia_ui_api::UiElementId;
use acacia_ui_api::motion::{
    UiAnimTarget, UiFillMode, UiIterationCount, UiKeyframeTrackInput, UiMotionHost, UiMotionPort, UiPlayState,
    UiPlaybackDirection, UiPropertyTrackCurve, UiTransitionCandidate,
};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{
    ColorScheme, ComputedStyle, Display, FillMode, HoverKind, IterationCount, KeyframesRule, MediaEnvironment,
    OverflowAxes, PlayState, PlaybackDirection, PointerPrecision, Position, PseudoElement, PseudoState, StyleContext,
    StyleResolver, Stylesheet, Viewport, any_rule_targets, damage_between,
};

use restyle::{
    restyle_custom_property_readers, restyle_inherited_font_size, restyle_root_font_size_readers,
    restyle_surface_readers,
};

use crate::containers::Containers;
use crate::css_loader::CascadingStyleSheets;
use crate::mounted::{MountedUiInstance, SelectionStyle, UiDocumentStore};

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
    pub pointer: PointerPrecision,
    /// Whether the reader can hover.
    pub hover: HoverKind,
    /// Whether the reader asked for less motion.
    pub reduced_motion: bool,
    /// The reader's preferred color scheme.
    pub color_scheme: ColorScheme,
}

impl Resource for UiMediaPreferences {}

fn drain_vec_preserving_capacity<T>(source: &mut Vec<T>) -> Vec<T> {
    let mut drained = Vec::with_capacity(source.len());
    drained.append(source);
    drained
}

// ---------------------------------------------------------------------------
// External stylesheet loading: request `.css` assets referenced by `<link>`
// tags, then restyle the canvas once they arrive.
//
// Scene activation preloads authored references. Authoring views and documents
// mounted explicitly at runtime still load progressively here. External sheets
// are appended after all inline sheets so they take precedence in the cascade.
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
            if let Some((scheme, rest)) = key.split_once(':')
                && scheme.eq_ignore_ascii_case("asset")
            {
                if let Ok(id) = rest.parse::<acacia_core::AssetId>() {
                    let handle = server.load::<CascadingStyleSheets>(id);
                    state.css_asset_orders.insert(handle.id(), order);
                    state.css_handles.push(handle);
                }
                continue;
            }
            match server.load_key::<CascadingStyleSheets>(&key) {
                Ok(handle) => {
                    state.css_asset_orders.insert(handle.id(), order);
                    state.css_handles.push(handle);
                }
                Err(err) => {
                    if !acacia_node::plugin::SceneAssetReferences::was_reported(world, &key) {
                        tracing::warn!("failed to load external stylesheet '{key}': {err}");
                    }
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
                acacia_core::AssetState::Loaded => {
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
                    if (state.external_stylesheets[order].is_none() || reloaded_assets.contains(&id))
                        && let Some(sheet) = state.css_handles[i].get()
                    {
                        state.external_stylesheets[order] = Some(sheet.stylesheet.clone());
                        restyled = true;
                    }
                    // Keep the handle: its shared asset slot is updated by hot
                    // reload, and the event above tells us when to refresh the
                    // cloned stylesheet mounted in this canvas.
                    i += 1;
                }
                acacia_core::AssetState::Failed | acacia_core::AssetState::Missing => {
                    let id = state.css_handles[i].id();
                    tracing::debug!(%id, "external stylesheet is unavailable");
                    state.css_handles.swap_remove(i);
                    if let Some(order) = state.css_asset_orders.remove(&id)
                        && state.external_stylesheets.get(order).is_some_and(Option::is_some)
                    {
                        state.external_stylesheets[order] = None;
                        restyled = true;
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

pub(crate) struct ElementMotionUpdate {
    pub element: UiElementId,
    pub check_transitions: bool,
    pub suppressed: Vec<UiAnimTarget>,
    pub transitions: Vec<UiTransitionCandidate>,
    pub animations: Vec<UiKeyframeTrackInput>,
}

pub(crate) struct CanvasMotionBatch {
    pub canvas: Entity,
    pub clock: ClockId,
    pub reduced_motion: bool,
    pub active_transition_elements: Vec<UiElementId>,
    pub elements: Vec<ElementMotionUpdate>,
}

pub(crate) fn begin_motion_batches(
    world: &World,
    preferences: UiMediaPreferences,
) -> (Option<&'static dyn UiMotionHost>, Vec<CanvasMotionBatch>) {
    let Some(host) = world
        .get_resource::<UiMotionPort>()
        .as_deref()
        .copied()
        .map(UiMotionPort::host)
    else {
        return (None, Vec::new());
    };
    let mut batches = Vec::new();
    if let Some(store) = world.get_resource::<UiDocumentStore>() {
        let mut active_tr = Vec::new();
        for (&canvas, state) in store.iter() {
            host.collect_canvas_transition_elements(world, canvas, &mut active_tr);
            batches.push(CanvasMotionBatch {
                canvas,
                clock: state.clock,
                reduced_motion: preferences.reduced_motion,
                active_transition_elements: std::mem::take(&mut active_tr),
                elements: Vec::new(),
            });
        }
    }
    (Some(host), batches)
}

pub(crate) fn flush_motion_batches(
    world: &mut World,
    host: Option<&'static dyn UiMotionHost>,
    batches: &[CanvasMotionBatch],
) {
    let Some(host) = host else {
        return;
    };
    let mut flushed = Vec::new();
    for batch in batches {
        if batch.elements.is_empty() {
            continue;
        }
        flushed.clear();
        flushed.reserve(batch.elements.len());
        for el in &batch.elements {
            flushed.push(el.element);
            if el.check_transitions {
                host.reconcile_element_transitions(
                    world,
                    batch.canvas,
                    batch.clock,
                    el.element,
                    batch.reduced_motion,
                    &el.suppressed,
                    &el.transitions,
                );
            }
            host.reconcile_element_animations(
                world,
                batch.canvas,
                batch.clock,
                el.element,
                batch.reduced_motion,
                &el.animations,
            );
        }
        host.flush_restyled_elements(world, batch.canvas, batch.clock, &flushed);
    }
}

pub fn ui_style_resolution_system(world: &mut World) {
    crate::motion::ensure_property_port(world);
    let preferences = world
        .get_resource::<UiMediaPreferences>()
        .map_or_else(UiMediaPreferences::default, |preferences| *preferences);
    let (host, mut motion_batches) = begin_motion_batches(world, preferences);

    {
        let frame_context = super::ui_frame_context(world);
        let resources = world.resources();
        let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
            return;
        };
        for (&entity, state) in store.iter_mut() {
            // A canvas whose viewport is not known yet is laid out in nothing, and
            // hundredths of nothing are nothing. The size is recorded either way,
            // so the values that read it are resolved again once it is known.
            state.settle_layout_structure();
            let media = media_for_canvas(state, &frame_context, preferences);
            if let Some(batch) = motion_batches.iter_mut().find(|batch| batch.canvas == entity) {
                batch.clock = state.clock;
                batch.reduced_motion = media.reduced_motion;
                resolve_styles_with_motion(state, media, Some(batch));
            } else {
                resolve_styles_with_motion(state, media, None);
            }
        }
    }

    flush_motion_batches(world, host, &motion_batches);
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
        keyboard_inset_bottom: frame_context.window_keyboard_inset(state.target_window),
        // A window's scale factor is how many physical pixels it draws per
        // layout pixel, which is what `resolution` asks for.
        resolution: frame_context.window_scale(state.target_window),
        pointer: preferences.pointer,
        hover: preferences.hover,
        reduced_motion: preferences.reduced_motion,
        color_scheme: frame_context
            .window_color_scheme(state.target_window)
            .unwrap_or(preferences.color_scheme),
    }
}

pub fn settle_pending_styles(state: &mut MountedUiInstance) {
    resolve_styles_for_canvas(state, state.last_style_environment.unwrap_or_default(), 0.0);
}

pub fn resolve_styles_for_canvas(state: &mut MountedUiInstance, media: MediaEnvironment, _time_secs: f64) {
    resolve_styles_with_motion(state, media, None);
}

pub(crate) fn resolve_styles_with_motion(
    state: &mut MountedUiInstance,
    media: MediaEnvironment,
    mut motion: Option<&mut CanvasMotionBatch>,
) {
    if !state.pending_layout_structure.is_empty() {
        state.ensure_layout_nodes();
    }
    restyle_structural_readers(state);
    if state.last_style_environment != Some(media) {
        let previous = state.last_style_environment.replace(media);
        restyle_surface_readers(state, previous, media);
    }
    loop {
        let resolved = resolve_dirty_styles(state, media, motion.as_deref_mut());
        // Display can move a span-only block between paragraph and flex/grid
        // layout. Retain generated boxes while reconciling the new ownership.
        if !super::inline_layout::queue_moved_ownership(state, &resolved) {
            break;
        }
        state.settle_layout_structure();
    }
}

fn resolve_dirty_styles(
    state: &mut MountedUiInstance,
    media: MediaEnvironment,
    mut motion: Option<&mut CanvasMotionBatch>,
) -> Vec<u32> {
    let mut resolved = Vec::new();
    let node_count = state.node_count();
    let mut clipping_changed = false;
    let prev_viewport_raw = super::scroll::viewport_raw_overflow(state).map(|(raw, _)| raw);
    let prev_root_overflow = state
        .nodes
        .get(state.root() as usize)
        .map(|node| node.computed_style.overflow());
    // Resolving a fragment costs a cascade of its own, so a document nobody
    // wrote a `::selection` rule in is asked this once rather than paying for
    // a resolve per element that could only ever answer with nothing.
    let selection_authored = any_rule_targets(&state.stylesheets, PseudoElement::Selection);
    let placeholder_authored = any_rule_targets(&state.stylesheets, PseudoElement::Placeholder);
    // The same question for the two slots that are boxes, asked once each so a
    // document that derives no box never resolves one.
    let boxes_authored = PseudoElement::BOXES.map(|slot| any_rule_targets(&state.stylesheets, slot));
    let parts_authored: Vec<(PseudoElement, bool)> = PseudoElement::PARTS
        .iter()
        .copied()
        .map(|slot| (slot, any_rule_targets(&state.stylesheets, slot)))
        .collect();
    for i in 0..node_count {
        let idx = i as u32;
        if !state.nodes[i].dirty.intersects(DirtyFlags::STYLE_DIRTY) {
            continue;
        }

        resolved.push(idx);

        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::record(crate::test_support::Work::Style(idx));

        let old_style = state.nodes[i].computed_style.clone();

        // A `title` hint is its owner's `::-acacia-tooltip`, so it inherits from
        // the owner rather than from the root it hangs under.
        let tooltip_owner = state.nodes[i].tooltip_owner;
        let parent_style = tooltip_owner
            .or(state.dom().nodes[i].parent)
            .map(|pi| state.nodes[pi as usize].computed_style.clone());

        let mut computed = if let (Some(owner), Some(owner_style)) = (tooltip_owner, parent_style.as_ref()) {
            let containers = Containers::stored(state.dom(), &state.nodes);
            StyleResolver::resolve_tooltip(
                &state.view(),
                owner,
                owner_style,
                &state.stylesheets,
                StyleContext {
                    media,
                    containers: &containers,
                },
            )
        } else if state.dom().nodes[i].is_text() {
            if let Some(parent) = parent_style.as_ref() {
                let mut s = acacia_ui_style::ComputedStyle::inherited_from(parent);
                s.propagate_text_decoration_from(parent, false);
                s
            } else {
                acacia_ui_style::ComputedStyle::default()
            }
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

        crate::systems::controls::split::style(state.view(), idx, &mut computed);

        // A closed runtime gate is not a style anyone wrote: it is the
        // instance's own answer to whether the element is showing, and it wins
        // over what the cascade resolved. Saying it as `display: none` is what
        // makes one gate enough -- layout, paint, hit-testing and semantics
        // already read `display`, so none of them learns about the gate -- and
        // it is what the damage below costs the frame.
        if !crate::systems::controls::panels::shown(state.view(), idx)
            || !state.nodes[i].visible
            || (crate::popup::authored::tag(state.view(), i as u32).is_some() && !state.popups.is_open(i as u32))
        {
            computed.display = Display::None;
        }

        // A popup is shown out of the flow it was written in, so while it is
        // open its box is positioned rather than laid out among its siblings:
        // it takes no space where it stands, it is sized by what it holds, and
        // the layer states where it goes. Saying it as `position: absolute` is
        // what keeps one answer enough, the same way the gate above says a
        // closed element as `display: none`.
        if state.popups.is_open(idx) {
            computed.position = Position::Fixed;
        }
        for entry in &state.nodes[i].immediate_material_properties {
            if let Some(value) = &entry.active_value {
                computed
                    .material_properties
                    .insert_in_place(&entry.property, value.clone());
            } else {
                computed.material_properties.reserve_slot(&entry.property);
            }
        }
        crate::motion::reapply_timeline_overrides(&state.nodes[i], &mut computed);

        let released_timeline = std::mem::take(&mut state.nodes[i].released_timeline_targets);
        let was_styled = state.nodes[i].styled;
        state.nodes[i].styled = true;
        if let Some(batch) = motion.as_deref_mut() {
            let element = state.identify(idx);
            let check_transitions = was_styled
                && (acacia_ui_style::declares_movement(&computed)
                    || batch.active_transition_elements.contains(&element));
            let suppressed = suppressed_targets(&state.nodes[i]);
            let transitions = if check_transitions {
                collect_transition_candidates(&old_style, &computed, &suppressed, &released_timeline)
            } else {
                Vec::new()
            };
            let animations = compile_animation_inputs(&state.stylesheets, &computed, media);
            record_element_motion(batch, element, check_transitions, suppressed, transitions, animations);
        }

        // A custom property that stands for something new reaches an element
        // only through the environment it inherits, so restyle the descendants
        // whose own declarations read it and leave the rest of the subtree
        // alone.
        let changed = old_style.custom_properties.difference(&computed.custom_properties);
        if !changed.is_empty() {
            let (dom, nodes) = state.split_mut();
            restyle_custom_property_readers(dom, nodes, idx, &changed, &computed.custom_properties);
        }

        // A box that became a query container, stopped being one, or answers
        // to a different name is a different answer to every query written
        // under it, so the subtree is asked again. What it answers with is the
        // box a layout measures, which the damage of these longhands asks for.
        if old_style.container_type != computed.container_type || old_style.container_name != computed.container_name {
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
        let old_fixed_cb = acacia_ui_layout::establishes_fixed_containing_block(&old_style);
        let new_fixed_cb = acacia_ui_layout::establishes_fixed_containing_block(&computed);
        let damage = damage_between(&old_style, &computed);
        structure::restyle_inherited_inputs(state, idx, &old_style, &computed);
        clipping_changed |= old_style.overflow() != computed.overflow();
        state.nodes[i].cascaded_overflow = OverflowAxes {
            x: computed.overflow_x,
            y: computed.overflow_y,
        };
        state.nodes[i].computed_style = computed;
        super::inline_layout::style_changed(state, idx, &old_style);
        let structural = if state.dom().nodes[i].is_element() {
            structure::read_matches(state, idx)
        } else {
            Default::default()
        };
        state.nodes[i].structural_matches = structural;
        state.nodes[i].dirty.remove(DirtyFlags::STYLE_DIRTY);
        state.nodes[i].mark(DirtyFlags::from(damage));
        if old_fixed_cb != new_fixed_cb || DirtyFlags::from(damage).contains(DirtyFlags::LAYOUT_DIRTY) {
            state.nodes[i].mark(DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
        }

        for &(slot, authored) in &parts_authored {
            let part_state = state.parts.state(idx, slot);
            let prev_rest = if slot == PseudoElement::Scrollbar {
                state.parts.get_in_state(idx, slot, PseudoState::empty()).cloned()
            } else {
                None
            };
            let rest = authored_pseudo_style(state, idx, slot, PseudoState::empty(), media, authored);
            let active = if !part_state.is_empty() {
                authored_pseudo_style(state, idx, slot, part_state, media, authored)
                    .filter(|style| rest.as_ref() != Some(style))
                    .map(|style| (part_state, style))
            } else {
                None
            };
            if state.parts.reconcile(idx, slot, rest, active) {
                state.nodes[i].mark(DirtyFlags::PAINT_DIRTY);
                if slot == PseudoElement::Scrollbar
                    && state.nodes[i].computed_style.scrollbar_gutter != acacia_ui_style::ScrollbarGutter::Auto
                {
                    let owner = &state.nodes[i].computed_style;
                    let next_rest = state.parts.get_in_state(idx, slot, PseudoState::empty());
                    if acacia_ui_layout::scrollbar_bar_thickness(owner, prev_rest.as_ref(), 1)
                        != acacia_ui_layout::scrollbar_bar_thickness(owner, next_rest, 1)
                    {
                        state.nodes[i].mark(DirtyFlags::LAYOUT_DIRTY);
                    }
                }
            }
        }

        crate::systems::layout::replaced::sync_node_taffy_style(state, idx);

        // An element's derived boxes inherit from the style just stored, so
        // they are resolved exactly when it is and never on their own.
        for (slot, authored) in PseudoElement::BOXES.into_iter().zip(boxes_authored) {
            let resolved = authored_pseudo_style(state, idx, slot, PseudoState::empty(), media, authored);
            let is_inline_formatted = state.inline_layout.formats(idx);
            let boxed_for_candidate = !state.inline_layout.manages(idx)
                && super::inline_layout::span_paragraph_candidate(state.view(), idx)
                && resolved
                    .as_ref()
                    .is_some_and(|style| style.display != Display::Inline || !super::inline_layout::text_sized(style));
            let (generated, inline_pseudo) = if is_inline_formatted && !boxed_for_candidate {
                let inline = resolved.filter(|style| style.display != Display::None && style.content.text().is_some());
                (None, inline)
            } else {
                (resolved, None)
            };
            state.reconcile_generated_box(idx, slot, generated);
            sync_inline_pseudo_style(state, idx, slot, inline_pseudo);
        }

        // `::selection` is derived the same way and is not a box: it says what
        // the selected run of this element's text is drawn in, so it changes
        // what the element paints and nothing about where anything sits.
        let selection_style = selection_fragment_style(state, idx, media, selection_authored);
        if state.nodes[i].selection_style != selection_style {
            state.nodes[i].selection_style = selection_style;
            state.nodes[i].mark(DirtyFlags::PAINT_DIRTY);
        }
        let placeholder_color = placeholder_fragment_color(state, idx, media, placeholder_authored);
        if state.nodes[i].placeholder_color != placeholder_color {
            state.nodes[i].placeholder_color = placeholder_color;
            state.nodes[i].mark(DirtyFlags::PAINT_DIRTY);
        }
    }
    super::scroll::propagate_viewport_overflow(state, prev_viewport_raw, prev_root_overflow, &mut clipping_changed);
    if clipping_changed {
        super::scroll::invalidate_extents(state);
    }
    resolved
}

/// What a `::selection` rule says the selected run of one element's text is
/// drawn in, or `None` when no rule says anything about it.
///
/// The fragment inherits from the element it belongs to, so only what an
/// author actually declared is kept: a fill nobody wrote is transparent, which
/// is the absence of a highlight rather than an invisible one, and a colour
/// nobody wrote is the colour the rest of the text is already drawn in.
fn selection_fragment_style(
    state: &MountedUiInstance,
    node: u32,
    media: MediaEnvironment,
    authored: bool,
) -> Option<SelectionStyle> {
    if !authored || !state.dom().nodes[node as usize].is_element() {
        return None;
    }
    let element_style = &state.nodes[node as usize].computed_style;
    let containers = Containers::stored(state.dom(), &state.nodes);
    let fragment = StyleResolver::resolve_pseudo_element(
        &state.view(),
        node,
        PseudoElement::Selection,
        PseudoState::empty(),
        element_style,
        &state.stylesheets,
        StyleContext {
            media,
            containers: &containers,
        },
    )?;
    Some(SelectionStyle {
        background: (fragment.background_color.a > 0.0).then_some(fragment.background_color),
        color: (fragment.color != element_style.color).then_some(fragment.color),
    })
}

/// What a `::placeholder` rule says a control's hint text is drawn in, or
/// `None` when no `::placeholder` rule targets `node`.
fn placeholder_fragment_color(
    state: &MountedUiInstance,
    node: u32,
    media: MediaEnvironment,
    authored: bool,
) -> Option<acacia_core::Color> {
    if !authored || !state.dom().nodes[node as usize].is_element() {
        return None;
    }
    let element_style = &state.nodes[node as usize].computed_style;
    let containers = Containers::stored(state.dom(), &state.nodes);
    let fragment = StyleResolver::resolve_pseudo_element(
        &state.view(),
        node,
        PseudoElement::Placeholder,
        PseudoState::empty(),
        element_style,
        &state.stylesheets,
        StyleContext {
            media,
            containers: &containers,
        },
    )?;
    Some(acacia_core::Color {
        a: fragment.color.a * fragment.opacity,
        ..fragment.color
    })
}

/// The computed style of one derived pseudo-element of `node`, before
/// deciding whether it lives as a layout `GeneratedBox` or inline content.
fn authored_pseudo_style(
    state: &MountedUiInstance,
    node: u32,
    slot: PseudoElement,
    part_state: PseudoState,
    media: MediaEnvironment,
    authored: bool,
) -> Option<ComputedStyle> {
    if !authored || !state.dom().nodes[node as usize].is_element() {
        return None;
    }
    let element_style = &state.nodes[node as usize].computed_style;
    let containers = Containers::stored(state.dom(), &state.nodes);
    StyleResolver::resolve_pseudo_element(
        &state.view(),
        node,
        slot,
        part_state,
        element_style,
        &state.stylesheets,
        StyleContext {
            media,
            containers: &containers,
        },
    )
}

fn sync_inline_pseudo_style(
    state: &mut MountedUiInstance,
    node: u32,
    slot: PseudoElement,
    inline_pseudo: Option<ComputedStyle>,
) {
    let key = (node, slot);
    let changed = match (state.inline_layout.inline_pseudos.get(&key), &inline_pseudo) {
        (Some(prev), Some(next)) => prev != next,
        (None, None) => false,
        _ => true,
    };
    if !changed {
        return;
    }
    match inline_pseudo {
        Some(style) => {
            state.inline_layout.inline_pseudos.insert(key, style);
        }
        None => {
            state.inline_layout.inline_pseudos.remove(&key);
        }
    }
    state.inline_layout.invalidate_inputs(node);
    state.nodes[node as usize].mark(DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
}

fn suppressed_targets(node: &crate::mounted::MountedNode) -> Vec<UiAnimTarget> {
    let mut suppressed: Vec<UiAnimTarget> = node
        .immediate_styles
        .iter()
        .copied()
        .map(UiAnimTarget::Longhand)
        .collect();
    for entry in &node.immediate_material_properties {
        if entry.active_value.is_some() {
            suppressed.push(UiAnimTarget::MaterialProperty(entry.property.clone()));
        }
    }
    for entry in &node.timeline_overrides {
        if entry.count > 0 && !suppressed.contains(&entry.target) {
            suppressed.push(entry.target.clone());
        }
    }
    suppressed
}

fn record_element_motion(
    batch: &mut CanvasMotionBatch,
    element: UiElementId,
    check_transitions: bool,
    suppressed: Vec<UiAnimTarget>,
    transitions: Vec<UiTransitionCandidate>,
    animations: Vec<UiKeyframeTrackInput>,
) {
    if let Some(existing) = batch.elements.iter_mut().find(|entry| entry.element == element) {
        existing.check_transitions |= check_transitions;
        existing.suppressed = suppressed;
        existing.animations = animations;
        for candidate in transitions {
            if let Some(prev) = existing
                .transitions
                .iter_mut()
                .find(|entry| entry.target == candidate.target)
            {
                prev.event_property = candidate.event_property;
                prev.new_value = candidate.new_value;
                prev.duration_secs = candidate.duration_secs;
                prev.delay_secs = candidate.delay_secs;
                prev.timing = candidate.timing;
            } else {
                existing.transitions.push(candidate);
            }
        }
        return;
    }
    batch.elements.push(ElementMotionUpdate {
        element,
        check_transitions,
        suppressed,
        transitions,
        animations,
    });
}

fn collect_transition_candidates(
    old_style: &ComputedStyle,
    new_style: &ComputedStyle,
    suppressed: &[UiAnimTarget],
    released_timeline: &[UiAnimTarget],
) -> Vec<UiTransitionCandidate> {
    let mut candidates = Vec::new();
    for row in acacia_ui_style::longhands() {
        let id = row.id();
        let target = UiAnimTarget::Longhand(id);
        if suppressed.contains(&target) {
            continue;
        }
        let Some(declared) = acacia_ui_style::transition_for(new_style, id) else {
            continue;
        };
        // Releasing a timeline override snaps back to the underlying CSS/script
        // layer instead of starting a spurious transition from the timeline value.
        let source_style = if released_timeline.contains(&target) {
            new_style
        } else {
            old_style
        };
        candidates.push(UiTransitionCandidate {
            target,
            event_property: id,
            old_value: row.animatable_value(source_style),
            new_value: row.animatable_value(new_style),
            duration_secs: declared.duration_secs,
            delay_secs: declared.delay_secs,
            timing: declared.timing_function,
        });
    }
    if !old_style.material_properties.is_empty() || !new_style.material_properties.is_empty() {
        let material_event_id = acacia_ui_style::longhand_id("-acacia-material").expect("a canonical longhand");
        let names: BTreeSet<&str> = old_style
            .material_properties
            .keys()
            .chain(new_style.material_properties.keys())
            .map(String::as_str)
            .collect();
        for name in names {
            let target = UiAnimTarget::MaterialProperty(name.to_owned());
            if suppressed.contains(&target) {
                continue;
            }
            let Some(declared) = acacia_ui_style::transition_for_material(new_style, name) else {
                continue;
            };
            let source_style = if released_timeline.contains(&target) {
                new_style
            } else {
                old_style
            };
            candidates.push(UiTransitionCandidate {
                target,
                event_property: material_event_id,
                old_value: source_style.material_properties.get(name).cloned(),
                new_value: new_style.material_properties.get(name).cloned(),
                duration_secs: declared.duration_secs,
                delay_secs: declared.delay_secs,
                timing: declared.timing_function,
            });
        }
    }
    candidates
}

fn rule_named<'a>(stylesheets: &'a [Stylesheet], name: &str) -> Option<&'a KeyframesRule> {
    stylesheets
        .iter()
        .rev()
        .find_map(|sheet| sheet.keyframes.iter().rev().find(|rule| rule.name == name))
}

fn convert_iteration_count(count: IterationCount) -> UiIterationCount {
    match count {
        IterationCount::Finite(n) => UiIterationCount::Finite(n),
        IterationCount::Infinite => UiIterationCount::Infinite,
    }
}

fn convert_direction(direction: PlaybackDirection) -> UiPlaybackDirection {
    match direction {
        PlaybackDirection::Normal => UiPlaybackDirection::Normal,
        PlaybackDirection::Reverse => UiPlaybackDirection::Reverse,
        PlaybackDirection::Alternate => UiPlaybackDirection::Alternate,
        PlaybackDirection::AlternateReverse => UiPlaybackDirection::AlternateReverse,
    }
}

fn convert_fill_mode(fill: FillMode) -> UiFillMode {
    match fill {
        FillMode::None => UiFillMode::None,
        FillMode::Forwards => UiFillMode::Forwards,
        FillMode::Backwards => UiFillMode::Backwards,
        FillMode::Both => UiFillMode::Both,
    }
}

fn convert_play_state(play_state: PlayState) -> UiPlayState {
    match play_state {
        PlayState::Running => UiPlayState::Running,
        PlayState::Paused => UiPlayState::Paused,
    }
}

fn compile_animation_inputs(
    stylesheets: &[Stylesheet],
    style: &ComputedStyle,
    media: MediaEnvironment,
) -> Vec<UiKeyframeTrackInput> {
    if style.animation_name.is_empty() {
        return Vec::new();
    }
    let context = acacia_ui_style::units::Context {
        font_size: style.font_size,
        root_font_size: style.root_font_size,
        viewport: media.viewport,
        container: None,
        safe_area: media.safe_area,
        keyboard_inset_bottom: media.keyboard_inset_bottom,
    };
    let mut inputs = Vec::new();
    for declared in acacia_ui_style::keyframes::animations(style) {
        let Some(name) = declared.name else {
            continue;
        };
        let Some(rule) = rule_named(stylesheets, name) else {
            continue;
        };
        let timeline = acacia_ui_style::keyframes::compile(rule, &declared, style, &context);
        let tracks: Vec<UiPropertyTrackCurve> = timeline
            .tracks
            .iter()
            .map(|track| match track.target() {
                acacia_ui_style::AnimationTarget::Longhand(id) => UiPropertyTrackCurve {
                    target: UiAnimTarget::Longhand(*id),
                    curve: track.curve().clone(),
                    baseline: acacia_ui_style::descriptor(*id).and_then(|row| row.animatable_value(style)),
                },
                acacia_ui_style::AnimationTarget::MaterialProperty(name) => UiPropertyTrackCurve {
                    target: UiAnimTarget::MaterialProperty(name.clone()),
                    curve: track.curve().clone(),
                    baseline: style.material_properties.get(name).cloned(),
                },
            })
            .collect();
        inputs.push(UiKeyframeTrackInput {
            name: name.to_owned(),
            tracks: Arc::from(tracks),
            duration_secs: timeline.duration_secs,
            delay_secs: timeline.delay_secs,
            iteration_count: convert_iteration_count(timeline.iteration_count),
            direction: convert_direction(timeline.direction),
            fill: convert_fill_mode(timeline.fill),
            play_state: convert_play_state(declared.play_state),
            timing: timeline.timing,
        });
    }
    inputs
}

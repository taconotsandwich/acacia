pub(crate) mod motion;
mod relations;
mod restyle;
mod structure;
pub(crate) use relations::RelationIndex;
pub(crate) use restyle::restyle_font_metric_readers;
pub(crate) use structure::restyle_structural_readers;

use acacia_core::{ClockId, Entity};
use acacia_ecs::{Resource, World};
use acacia_loader::AssetServer;
use acacia_ui_api::UIElementId;
use acacia_ui_api::motion::{UIKeyframeTrackInput, UIMotionHost, UIMotionPort, UITransitionCandidate};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{
    ColorScheme, ComputedStyle, Display, HoverKind, MediaEnvironment, OverflowAxes, PointerPrecision, Position,
    PseudoElement, PseudoState, StyleContext, StyleResolver, Viewport, any_rule_targets, damage_between,
};

use motion::{collect_transition_candidates, compile_animation_inputs, record_element_motion};
use restyle::{
    restyle_custom_property_readers, restyle_inherited_font_size, restyle_root_font_readers, restyle_surface_readers,
};

use crate::containers::Containers;
use crate::css_loader::CascadingStyleSheets;
use crate::mounted::{MountedUIInstance, SelectionStyle, UIDocumentStore};

/// What the surface reports about how a document is being read, beyond the box
/// it is laid out in: how it is pointed at, and whether less motion was asked
/// for.
///
/// No window system this engine runs on answers all of it, and none answers
/// any of it the same way, so it is stated once here and every canvas reads
/// the same answer. The defaults are the ones CSS states for a surface that
/// says nothing: a fine pointer that can hover, and motion as authored.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct UIMediaPreferences {
    /// What the reader points with.
    pub pointer: PointerPrecision,
    /// Whether the reader can hover.
    pub hover: HoverKind,
    /// Whether the reader asked for less motion.
    pub reduced_motion: bool,
    /// The reader's preferred color scheme.
    pub color_scheme: ColorScheme,
}

impl Resource for UIMediaPreferences {}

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
// mounted explicitly at runtime still load progressively here. A linked sheet
// cascades at its `<link>`'s place among the inline styles, as in a browser.
// ---------------------------------------------------------------------------

/// Request `CascadingStyleSheets` loads for any pending css keys on each canvas.
pub fn ui_css_load_system(world: &mut World) {
    let resources = world.resources();
    let Some(server) = resources.borrow::<AssetServer>() else {
        return;
    };
    let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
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

/// Poll requested external stylesheet handles; place loaded sheets in the
/// canvas cascade, each at its link's place, and mark the tree STYLE_DIRTY so
/// styles re-resolve. Loaded handles remain bound so reload events can replace
/// their mounted clone in place; failed or missing handles are dropped and any
/// mounted clone is removed from the cascade.
pub fn ui_css_restyle_system(world: &mut World) {
    let reloaded_assets = super::canvas_sync::reloaded_asset_ids(world);
    let Some(store) = world.get_resource_mut::<UIDocumentStore>() else {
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
                        let base = crate::mounted::resolve_urls::base_of(
                            state.external_css_keys.get(order).map(String::as_str),
                        );
                        state.external_stylesheets[order] = Some(match base {
                            Some(base) => crate::mounted::resolve_urls::resolve_stylesheet(&sheet.stylesheet, base),
                            None => sheet.stylesheet.clone(),
                        });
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
            state.place_external_stylesheets();
            let root = state.root();
            if let Some(mut live) = state.live_node_mut(root) {
                live.mark_dirty(DirtyFlags::STYLE_DIRTY);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Style resolution: cascade CSS rules onto dirty nodes
// ---------------------------------------------------------------------------

pub(crate) struct ElementMotionUpdate {
    pub element: UIElementId,
    pub check_transitions: bool,
    pub transitions: Vec<UITransitionCandidate>,
    pub animations: Vec<UIKeyframeTrackInput>,
}

pub(crate) struct CanvasMotionBatch {
    pub canvas: Entity,
    pub clock: ClockId,
    pub reduced_motion: bool,
    pub active_transition_elements: Vec<UIElementId>,
    pub elements: Vec<ElementMotionUpdate>,
}

pub(crate) fn begin_motion_batches(
    world: &World,
    preferences: UIMediaPreferences,
) -> (Option<&'static dyn UIMotionHost>, Vec<CanvasMotionBatch>) {
    let Some(host) = world
        .get_resource::<UIMotionPort>()
        .as_deref()
        .copied()
        .map(UIMotionPort::host)
    else {
        return (None, Vec::new());
    };
    let mut batches = Vec::new();
    if let Some(store) = world.get_resource::<UIDocumentStore>() {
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
    host: Option<&'static dyn UIMotionHost>,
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
        .get_resource::<UIMediaPreferences>()
        .map_or_else(UIMediaPreferences::default, |preferences| *preferences);
    let (host, mut motion_batches) = begin_motion_batches(world, preferences);

    {
        let frame_context = super::ui_frame_context(world);
        let resources = world.resources();
        // `ch` and `ex` are measured in the fonts the text system holds, taken
        // once a frame so every style resolved before the next one agrees.
        let fonts = resources
            .borrow::<acacia_ui_text::FontSystem>()
            .map(|fonts| fonts.metrics_source());
        let Some(mut store) = resources.borrow_mut::<UIDocumentStore>() else {
            return;
        };
        for (&entity, state) in store.iter_mut() {
            if let Some(fonts) = &fonts {
                restyle_font_metric_readers(state, fonts);
            }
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
    state: &MountedUIInstance,
    frame_context: &super::UIFrameContext,
    preferences: UIMediaPreferences,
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

pub fn settle_pending_styles(state: &mut MountedUIInstance) {
    resolve_styles_for_canvas(state, state.last_style_environment.unwrap_or_default(), 0.0);
}

pub fn resolve_styles_for_canvas(state: &mut MountedUIInstance, media: MediaEnvironment, _time_secs: f64) {
    resolve_styles_with_motion(state, media, None);
}

pub(crate) fn resolve_styles_with_motion(
    state: &mut MountedUIInstance,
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
    state: &mut MountedUIInstance,
    media: MediaEnvironment,
    mut motion: Option<&mut CanvasMotionBatch>,
) -> Vec<u32> {
    let mut resolved = Vec::new();
    let mut clipping_changed = false;
    let prev_viewport_raw = super::scroll::viewport_raw_overflow(state).map(|(raw, _)| raw);
    let prev_root_overflow = state.view().live_node(state.root()).map(|node| node.style().overflow());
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
    let mut cursor = 0u32;
    while let Some(idx) = state.next_live_index(cursor) {
        cursor = idx + 1;
        let (computed, is_element) = {
            let view = state.view();
            let Some(live) = view.live_node(idx) else {
                continue;
            };
            if !live.state().dirty.intersects(DirtyFlags::STYLE_DIRTY) {
                continue;
            }

            resolved.push(idx);

            #[cfg(any(test, feature = "test-support"))]
            crate::test_support::record(crate::test_support::Work::Style(idx));

            // A `title` hint is its owner's `::-acacia-tooltip`, so it inherits from
            // the owner rather than from the root it hangs under.
            let tooltip_owner = live.state().tooltip_owner;
            let parent_style = tooltip_owner
                .or_else(|| live.parent())
                .and_then(|pi| view.live_node(pi))
                .map(|parent| parent.style());

            let picker_owner = state
                .input_picker
                .as_ref()
                .filter(|picker| picker.host() == idx)
                .and_then(|picker| picker.styled_for())
                .and_then(|owner| view.live_node(owner).map(|live| (owner, live.style())));
            let mut computed = if let Some((owner, owner_style)) = picker_owner {
                // The popup an input picks in is that input's `::-acacia-picker`.
                let containers = Containers::stored(view);
                StyleResolver::resolve_owned_box(
                    &view,
                    owner,
                    PseudoElement::InputPicker,
                    state.popups.is_open(idx),
                    owner_style,
                    &state.stylesheets,
                    StyleContext {
                        media,
                        containers: &containers,
                        fonts: &state.font_metrics,
                    },
                )
            } else if live.state().in_picker && live.node().is_element() {
                // What the popup holds is the runtime's own: only the
                // user-agent picker sheet styles it.
                let containers = Containers::stored(view);
                StyleResolver::resolve_picker_part(
                    &view,
                    idx,
                    parent_style.unwrap_or(&acacia_ui_style::ComputedStyle::default()),
                    StyleContext {
                        media,
                        containers: &containers,
                        fonts: &state.font_metrics,
                    },
                )
            } else if let (Some(owner), Some(owner_style)) = (tooltip_owner, parent_style) {
                let containers = Containers::stored(view);
                StyleResolver::resolve_owned_box(
                    &view,
                    owner,
                    PseudoElement::Tooltip,
                    state.popups.is_open(idx),
                    owner_style,
                    &state.stylesheets,
                    StyleContext {
                        media,
                        containers: &containers,
                        fonts: &state.font_metrics,
                    },
                )
            } else if let Some(details) = live.state().default_summary_owner {
                let mut s = parent_style
                    .map(acacia_ui_style::ComputedStyle::inherited_from)
                    .unwrap_or_default();
                s.display = Display::ListItem;
                s.list_style_position = acacia_ui_style::ListStylePosition::Inside;
                s.list_style_type = if crate::systems::controls::panels::expanded(view, details) {
                    acacia_ui_style::ListStyleType::DisclosureOpen
                } else {
                    acacia_ui_style::ListStyleType::DisclosureClosed
                };
                s.padding.left = acacia_ui_style::LengthPercentage::Px(s.font_size * 0.859375);
                s
            } else if live.node().is_text() {
                if let Some(parent) = parent_style {
                    let mut s = acacia_ui_style::ComputedStyle::inherited_from(parent);
                    s.propagate_text_decoration_from(parent, false);
                    s
                } else {
                    acacia_ui_style::ComputedStyle::default()
                }
            } else {
                let (computed, refused) = {
                    let containers = Containers::stored(view);
                    StyleResolver::resolve_with_diagnostics(
                        &view,
                        idx,
                        parent_style,
                        &state.stylesheets,
                        StyleContext {
                            media,
                            containers: &containers,
                            fonts: &state.font_metrics,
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
            // it is what the damage below costs the frame. A closed authored popup
            // is not such a gate: the user-agent sheet hides it by selector, so an
            // author rule that sets its `display` shows it. The runtime's own hint
            // and input-picker boxes are no different: the sheet hides them
            // through their owner's `:open`.
            if !crate::systems::controls::panels::details_shown(view, idx) || !live.state().visible {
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
                computed.display = acacia_ui_style::blockify_display(computed.display);
            }
            (computed, live.node().is_element())
        };

        let (old_style, was_styled) = {
            let mut live = state.live_node_mut(idx).expect("live style target");
            let entry = live.state_mut();
            let old_style = entry.computed_style.clone();
            let was_styled = entry.styled;
            entry.styled = true;
            (old_style, was_styled)
        };
        if let Some(batch) = motion.as_deref_mut() {
            let element = state.identify(idx);
            let check_transitions = was_styled
                && (acacia_ui_style::declares_movement(&computed)
                    || batch.active_transition_elements.contains(&element));
            let transitions = if check_transitions {
                collect_transition_candidates(&old_style, &computed)
            } else {
                Vec::new()
            };
            let animations = compile_animation_inputs(&state.stylesheets, &computed, media, &state.font_metrics);
            record_element_motion(batch, element, check_transitions, transitions, animations);
        }

        // A custom property that stands for something new reaches an element
        // only through the environment it inherits, so restyle the descendants
        // whose own declarations read it and leave the rest of the subtree
        // alone.
        let changed = old_style.custom_properties.difference(&computed.custom_properties);
        if !changed.is_empty() {
            restyle_custom_property_readers(state, idx, &changed, &computed.custom_properties);
        }

        // A box that became a query container, stopped being one, or answers
        // to a different name is a different answer to every query written
        // under it, so the subtree is asked again. What it answers with is the
        // box a layout measures, which the damage of these longhands asks for.
        if (old_style.container_type != computed.container_type || old_style.container_name != computed.container_name)
            && let Some(mut live) = state.live_node_mut(idx)
        {
            live.mark_dirty(DirtyFlags::STYLE_DIRTY);
        }

        // A font size that changed is inherited by the elements under it, and
        // is what their `em` lengths measure against, so they are read again.
        // How far the change carries is their own answer to the same question:
        // an element that pins its font size ends the walk there.
        if old_style.font_size != computed.font_size {
            restyle_inherited_font_size(state, idx);
        }
        // The root's font size and line height are what every `rem` and `rlh`
        // in the document stand for. They reach an element by inheritance
        // rather than by its own declarations, so they are carried down as
        // they are and only the elements that wrote `rem` or `rlh` have
        // anything to recompute.
        if old_style.root_font_size != computed.root_font_size
            || old_style.root_line_height != computed.root_line_height
        {
            restyle_root_font_readers(state, idx, computed.root_font_size, computed.root_line_height);
        }

        // Rebuild only what the change actually costs: every longhand states
        // its own damage on its registry row.
        let old_fixed_cb = acacia_ui_layout::establishes_fixed_containing_block(&old_style);
        let new_fixed_cb = acacia_ui_layout::establishes_fixed_containing_block(&computed);
        let damage = damage_between(&old_style, &computed);
        structure::restyle_inherited_inputs(state, idx, &old_style, &computed);
        clipping_changed |= old_style.overflow() != computed.overflow();
        {
            let mut live = state.live_node_mut(idx).expect("live style target");
            let entry = live.state_mut();
            entry.cascaded_overflow = OverflowAxes {
                x: computed.overflow_x,
                y: computed.overflow_y,
            };
            entry.computed_style = computed;
        }
        super::inline_layout::style_changed(state, idx, &old_style);
        let structural = if is_element {
            structure::read_matches(state, idx)
        } else {
            Default::default()
        };
        {
            let mut live = state.live_node_mut(idx).expect("live style target");
            let entry = live.state_mut();
            entry.structural_matches = structural;
            entry.dirty.remove(DirtyFlags::STYLE_DIRTY);
            entry.mark(DirtyFlags::from(damage));
            if old_fixed_cb != new_fixed_cb || DirtyFlags::from(damage).contains(DirtyFlags::LAYOUT_DIRTY) {
                entry.mark(DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
            }
        }
        if is_element {
            super::layout::repaint_collapsed_cells(state, idx, &old_style);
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
                let mark_layout = slot == PseudoElement::Scrollbar
                    && state.view().live_node(idx).is_some_and(|live| {
                        let owner = live.style();
                        if owner.scrollbar_gutter == acacia_ui_style::ScrollbarGutter::Auto {
                            return false;
                        }
                        let next_rest = state.parts.get_in_state(idx, slot, PseudoState::empty());
                        acacia_ui_layout::scrollbar_bar_thickness(owner, prev_rest.as_ref(), 1)
                            != acacia_ui_layout::scrollbar_bar_thickness(owner, next_rest, 1)
                    });
                if let Some(mut live) = state.live_node_mut(idx) {
                    live.mark_local(DirtyFlags::PAINT_DIRTY);
                    if mark_layout {
                        live.mark_local(DirtyFlags::LAYOUT_DIRTY);
                    }
                }
                if slot == PseudoElement::DetailsContent && state.view().node(idx).tag == "details" {
                    let children: Vec<u32> = state.view().children(idx).to_vec();
                    for child in children {
                        if let Some(mut live) = state.live_node_mut(child) {
                            live.mark_dirty(DirtyFlags::STYLE_DIRTY);
                        }
                    }
                }
            }
        }

        crate::systems::layout::replaced::sync_node_taffy_style(state, idx);

        // An element's derived boxes inherit from the style just stored, so
        // they are resolved exactly when it is and never on their own.
        for (slot, authored) in PseudoElement::BOXES.into_iter().zip(boxes_authored) {
            let resolved = file_selector_button(state, idx, slot, media)
                .or_else(|| authored_pseudo_style(state, idx, slot, PseudoState::empty(), media, authored));
            let is_inline_formatted = state.inline_layout.formats(idx);
            let owner_in_flex_grid =
                crate::systems::geometry::stacking::owner_makes_pseudo_flex_or_grid_item(state.view(), idx);
            let fits_inline = resolved.as_ref().is_some_and(|style| {
                crate::systems::geometry::stacking::pseudo_fits_inline_text_only(style, owner_in_flex_grid)
            });
            let (generated, inline_pseudo) = if is_inline_formatted && fits_inline {
                (None, resolved)
            } else {
                (resolved, None)
            };
            if let Some(mut live) = state.live_node_mut(idx) {
                live.reconcile_generated_box(slot, generated);
            }
            sync_inline_pseudo_style(state, idx, slot, inline_pseudo);
        }

        // `::selection` is derived the same way and is not a box: it says what
        // the selected run of this element's text is drawn in, so it changes
        // what the element paints and nothing about where anything sits.
        let selection_style = selection_fragment_style(state, idx, media, selection_authored);
        if let Some(mut live) = state.live_node_mut(idx)
            && live.state().selection_style != selection_style
        {
            live.state_mut().selection_style = selection_style;
            live.mark_local(DirtyFlags::PAINT_DIRTY);
        }
        let placeholder_color = placeholder_fragment_color(state, idx, media, placeholder_authored);
        if let Some(mut live) = state.live_node_mut(idx)
            && live.state().placeholder_color != placeholder_color
        {
            live.state_mut().placeholder_color = placeholder_color;
            live.mark_local(DirtyFlags::PAINT_DIRTY);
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
    state: &MountedUIInstance,
    node: u32,
    media: MediaEnvironment,
    authored: bool,
) -> Option<SelectionStyle> {
    let view = state.view();
    let live = view.live_node(node)?;
    if !authored || !live.node().is_element() {
        return None;
    }
    let element_style = live.style();
    let containers = Containers::stored(view);
    let fragment = StyleResolver::resolve_pseudo_element(
        &view,
        node,
        PseudoElement::Selection,
        PseudoState::empty(),
        element_style,
        &state.stylesheets,
        StyleContext {
            media,
            containers: &containers,
            fonts: &state.font_metrics,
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
    state: &MountedUIInstance,
    node: u32,
    media: MediaEnvironment,
    authored: bool,
) -> Option<acacia_core::Color> {
    let view = state.view();
    let live = view.live_node(node)?;
    if !authored || !live.node().is_element() {
        return None;
    }
    let element_style = live.style();
    let containers = Containers::stored(view);
    let fragment = StyleResolver::resolve_pseudo_element(
        &view,
        node,
        PseudoElement::Placeholder,
        PseudoState::empty(),
        element_style,
        &state.stylesheets,
        StyleContext {
            media,
            containers: &containers,
            fonts: &state.font_metrics,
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
    state: &MountedUIInstance,
    node: u32,
    slot: PseudoElement,
    part_state: PseudoState,
    media: MediaEnvironment,
    authored: bool,
) -> Option<ComputedStyle> {
    let view = state.view();
    let live = view.live_node(node)?;
    if !authored || !live.node().is_element() {
        return None;
    }
    let element_style = live.style();
    let containers = Containers::stored(view);
    StyleResolver::resolve_pseudo_element(
        &view,
        node,
        slot,
        part_state,
        element_style,
        &state.stylesheets,
        StyleContext {
            media,
            containers: &containers,
            fonts: &state.font_metrics,
        },
    )
}

/// A file input's `::file-selector-button`, which the runtime lays out and
/// paints as the input's `::before` box, since an input has no `::before` of
/// its own on the web. Its user-agent defaults come first, its text is the
/// button's label, and its font and colour are the input's unless a rule
/// says otherwise.
fn file_selector_button(
    state: &MountedUIInstance,
    node: u32,
    slot: PseudoElement,
    media: MediaEnvironment,
) -> Option<ComputedStyle> {
    let view = state.view();
    if slot != PseudoElement::Before || !crate::systems::controls::file::is_file(view, node) {
        return None;
    }
    let containers = Containers::stored(view);
    let mut style = StyleResolver::resolve_owned_box(
        &view,
        node,
        PseudoElement::FileSelectorButton,
        true,
        view.live_node(node)?.style(),
        &state.stylesheets,
        StyleContext {
            media,
            containers: &containers,
            fonts: &state.font_metrics,
        },
    );
    style.content =
        acacia_ui_style::GeneratedContent::Text(crate::systems::controls::file::button_label(view, node).to_owned());
    Some(style)
}

fn sync_inline_pseudo_style(
    state: &mut MountedUIInstance,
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
    if let Some(mut live) = state.live_node_mut(node) {
        live.mark_local(DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
    }
}

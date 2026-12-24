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

use crate::components::{SelectionStyle, UIComputedStyle, UIElement, UILayoutState, UIPartStyles};
use crate::containers::Containers;
use crate::css_loader::CascadingStyleSheets;
use crate::ecs_dom::{UITreeView, UIWorldViews, collect_pre_order, ui_children};
use crate::mounted::{MountedUIInstance, UIDocumentStore};

/// What the surface reports about how a document is being read, beyond the box
/// it is laid out in.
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
/// canvas cascade and mark the tree `STYLE_DIRTY`.
pub fn ui_css_restyle_system(world: &mut World) {
    let reloaded_assets = super::canvas_sync::reloaded_asset_ids(world);
    UIDocumentStore::for_each_instance_mut(world, |world, _entity, state| {
        if state.css_handles.is_empty() {
            return;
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
                        let parsed = acacia_ui_core::engine::stylesheet(&sheet);
                        state.external_stylesheets[order] = Some(match base {
                            Some(base) => crate::mounted::resolve_urls::resolve_stylesheet(parsed, base),
                            None => parsed.clone(),
                        });
                        restyled = true;
                    }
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
            state.mark_dirty_slot(world, root, DirtyFlags::STYLE_DIRTY);
        }
    });
}

// ---------------------------------------------------------------------------
// Style resolution: cascade CSS rules onto dirty nodes
// ---------------------------------------------------------------------------

pub(crate) struct ElementMotionUpdate {
    pub element: Entity,
    pub check_transitions: bool,
    pub transitions: Vec<UITransitionCandidate>,
    pub animations: Vec<UIKeyframeTrackInput>,
}

pub(crate) struct CanvasMotionBatch {
    pub canvas: Entity,
    pub clock: ClockId,
    pub reduced_motion: bool,
    pub active_transition_elements: Vec<Entity>,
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
    let frame_context = super::ui_frame_context(world).clone();
    let fonts = world
        .get_resource::<acacia_text::FontSystem>()
        .map(|fonts| fonts.metrics_source());

    UIDocumentStore::for_each_instance_mut(world, |world, entity, state| {
        if let Some(fonts) = &fonts {
            restyle_font_metric_readers(world, state, fonts);
        }
        let media = media_for_canvas(state, &frame_context, preferences);
        if let Some(batch) = motion_batches.iter_mut().find(|batch| batch.canvas == entity) {
            batch.clock = state.clock;
            batch.reduced_motion = media.reduced_motion;
            resolve_styles_with_motion(world, state, media, Some(batch), true);
        } else {
            resolve_styles_with_motion(world, state, media, None, true);
        }
    });

    flush_motion_batches(world, host, &motion_batches);
}

/// The surface a canvas's conditions and viewport units are answered against.
pub(crate) fn media_for_canvas(
    state: &MountedUIInstance,
    frame_context: &super::UIFrameContext,
    preferences: UIMediaPreferences,
) -> MediaEnvironment {
    let (width, height) = super::layout::canvas_size(state, frame_context).unwrap_or((0.0, 0.0));
    MediaEnvironment {
        viewport: Viewport { width, height },
        safe_area: frame_context.window_safe_area(state.target_window),
        keyboard_inset_bottom: frame_context.window_keyboard_inset(state.target_window),
        resolution: frame_context.window_scale(state.target_window),
        pointer: preferences.pointer,
        hover: preferences.hover,
        reduced_motion: preferences.reduced_motion,
        color_scheme: frame_context
            .window_color_scheme(state.target_window)
            .unwrap_or(preferences.color_scheme),
        text_scale: 1.0,
    }
}

pub fn settle_pending_styles(world: &mut World, state: &mut MountedUIInstance) {
    resolve_styles_for_canvas(world, state, state.last_style_environment.unwrap_or_default(), 0.0);
}

pub fn resolve_styles_for_canvas(
    world: &mut World,
    state: &mut MountedUIInstance,
    media: MediaEnvironment,
    _time_secs: f64,
) {
    resolve_styles_with_motion(world, state, media, None, false);
}

pub(crate) fn resolve_styles_with_motion(
    world: &mut World,
    state: &mut MountedUIInstance,
    media: MediaEnvironment,
    mut motion: Option<&mut CanvasMotionBatch>,
    settle_structure: bool,
) {
    if !state.pending_layout_structure.is_empty() {
        state.ensure_layout_nodes(world);
    }
    restyle_structural_readers(world, state);
    if state.last_style_environment != Some(media) {
        let previous = state.last_style_environment.replace(media);
        restyle_surface_readers(world, state, previous, media);
    }
    loop {
        let resolved = resolve_dirty_styles(world, state, media, motion.as_deref_mut());
        let moved = super::inline_layout::queue_moved_ownership(world, state, &resolved);
        if moved {
            state.settle_layout_structure(world);
            continue;
        }
        if settle_structure && !state.pending_layout_structure.is_empty() {
            state.settle_layout_structure(world);
            if state.any_dirty(world, DirtyFlags::STYLE_DIRTY) {
                continue;
            }
        }
        break;
    }
}

fn resolve_dirty_styles(
    world: &mut World,
    state: &mut MountedUIInstance,
    media: MediaEnvironment,
    mut motion: Option<&mut CanvasMotionBatch>,
) -> Vec<Entity> {
    let mut resolved = Vec::new();
    let mut clipping_changed = false;
    let prev_viewport_raw = super::scroll::viewport_raw_overflow(world, state).map(|(raw, _)| raw);
    let prev_root_overflow = state
        .try_style(world, state.root())
        .as_deref()
        .map(ComputedStyle::overflow);
    let selection_authored = any_rule_targets(&state.stylesheets, PseudoElement::Selection);
    let placeholder_authored = any_rule_targets(&state.stylesheets, PseudoElement::Placeholder);
    let boxes_authored = PseudoElement::BOXES.map(|slot| any_rule_targets(&state.stylesheets, slot));
    let parts_authored: Vec<(PseudoElement, bool)> = PseudoElement::PARTS
        .iter()
        .copied()
        .map(|slot| (slot, any_rule_targets(&state.stylesheets, slot)))
        .collect();

    let mut nodes = collect_pre_order(world, state.root()).into_iter();
    loop {
        let (idx, computed, is_element) = {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            // Styling one node can dirty the ones after it, so each search
            // reads the flags as they are now.
            let Some(idx) =
                nodes.find(|&node| view.is_live(node) && view.dirty(node).intersects(DirtyFlags::STYLE_DIRTY))
            else {
                break;
            };
            resolved.push(idx);

            #[cfg(any(test, feature = "test-support"))]
            crate::test_support::record(crate::test_support::Work::Style(idx));

            let tooltip_owner = view.tooltip_owner(idx);
            let parent_style = tooltip_owner
                .or_else(|| view.parent(idx))
                .and_then(|pi| view.try_style(pi));

            let picker_owner = state
                .input_picker
                .as_ref()
                .filter(|picker| picker.host() == idx)
                .and_then(|picker| picker.styled_for())
                .and_then(|owner| view.try_style(owner).map(|style| (owner, style)));
            let mut computed = if let Some((owner, owner_style)) = picker_owner {
                let containers = Containers::stored(view);
                StyleResolver::resolve_builtin_picker(
                    &view,
                    owner,
                    state.popups.is_open(idx),
                    owner_style,
                    StyleContext {
                        media,
                        containers: &containers,
                        fonts: &state.font_metrics,
                    },
                )
            } else if view.is_picker_node(idx) && view.is_element(idx) {
                let containers = Containers::stored(view);
                StyleResolver::resolve_picker_part(
                    &view,
                    idx,
                    parent_style.unwrap_or(&ComputedStyle::default()),
                    StyleContext {
                        media,
                        containers: &containers,
                        fonts: &state.font_metrics,
                    },
                )
            } else if let (Some(owner), Some(owner_style)) = (tooltip_owner, parent_style) {
                let containers = Containers::stored(view);
                StyleResolver::resolve_builtin_tooltip(
                    &view,
                    owner,
                    state.popups.is_open(idx),
                    owner_style,
                    StyleContext {
                        media,
                        containers: &containers,
                        fonts: &state.font_metrics,
                    },
                )
            } else if let Some(details) = view.default_summary_owner(idx) {
                let mut s = parent_style.map(ComputedStyle::inherited_from).unwrap_or_default();
                s.display = Display::ListItem;
                s.list_style_position = acacia_ui_style::ListStylePosition::Inside;
                s.list_style_type = if crate::systems::controls::panels::expanded(view, details) {
                    acacia_ui_style::ListStyleType::DisclosureOpen
                } else {
                    acacia_ui_style::ListStyleType::DisclosureClosed
                };
                s.padding.left = acacia_ui_style::LengthPercentage::Px(s.font_size * 0.859375);
                s
            } else if view.is_text(idx) {
                if let Some(parent) = parent_style {
                    let mut s = ComputedStyle::inherited_from(parent);
                    s.propagate_text_decoration_from(parent, false);
                    s
                } else {
                    ComputedStyle::default()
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
                for diagnostic in &refused {
                    tracing::warn!(
                        target: "acacia_ui::css",
                        node = ?idx,
                        "refused style value: {diagnostic}"
                    );
                }
                computed
            };

            if !crate::systems::controls::panels::details_shown(view, idx) {
                computed.display = Display::None;
            }
            if state.popups.is_open(idx) {
                computed.position = Position::Fixed;
                computed.display = acacia_ui_style::blockify_display(computed.display);
            }
            (idx, computed, view.is_element(idx))
        };

        let (old_style, was_styled) = {
            let entry = world
                .get_component_mut::<UIComputedStyle>(idx)
                .expect("live style target");
            let old_style = entry.computed.clone();
            let was_styled = entry.styled;
            entry.styled = true;
            (old_style, was_styled)
        };
        if let Some(batch) = motion.as_deref_mut() {
            let check_transitions = was_styled
                && (acacia_ui_style::declares_movement(&computed) || batch.active_transition_elements.contains(&idx));
            let transitions = if check_transitions {
                collect_transition_candidates(&old_style, &computed)
            } else {
                Vec::new()
            };
            let animations = compile_animation_inputs(&state.stylesheets, &computed, media, &state.font_metrics);
            record_element_motion(batch, idx, check_transitions, transitions, animations);
        }

        let changed = old_style.custom_properties.difference(&computed.custom_properties);
        if !changed.is_empty() {
            restyle_custom_property_readers(world, idx, &changed, &computed.custom_properties);
        }
        if old_style.container_type != computed.container_type || old_style.container_name != computed.container_name {
            state.mark_dirty_slot(world, idx, DirtyFlags::STYLE_DIRTY);
        }
        if old_style.font_size != computed.font_size {
            restyle_inherited_font_size(world, idx);
        }
        if old_style.root_font_size != computed.root_font_size
            || old_style.root_line_height != computed.root_line_height
        {
            restyle_root_font_readers(world, idx, computed.root_font_size, computed.root_line_height);
        }

        let old_fixed_cb = acacia_ui_layout::establishes_fixed_containing_block(&old_style);
        let new_fixed_cb = acacia_ui_layout::establishes_fixed_containing_block(&computed);
        let damage = damage_between(&old_style, &computed);
        structure::restyle_inherited_inputs(world, idx, &old_style, &computed);
        clipping_changed |= old_style.overflow() != computed.overflow();
        {
            let entry = world
                .get_component_mut::<UIComputedStyle>(idx)
                .expect("live style target");
            entry.cascaded_overflow = OverflowAxes {
                x: computed.overflow_x,
                y: computed.overflow_y,
            };
            entry.computed = computed;
        }
        let RestyleEffects {
            structural,
            collapsed_cells,
            parts,
            boxes,
            selection_style,
            placeholder_color,
        } = {
            let views = UIWorldViews::new(world);
            super::inline_layout::style_changed(&views, state, idx, &old_style);
            crate::systems::layout::replaced::sync_node_taffy_style(&views, state, idx);
            let structural = if is_element {
                structure::read_matches(&views, state, idx)
            } else {
                Default::default()
            };
            let view = views.tree(state);
            RestyleEffects {
                structural,
                collapsed_cells: if is_element {
                    super::layout::collapsed_cells_to_repaint(view, idx, &old_style)
                } else {
                    Vec::new()
                },
                parts: if is_element {
                    part_styles(view, state, idx, media, &parts_authored)
                } else {
                    Vec::new()
                },
                boxes: generated_box_styles(view, state, idx, media, boxes_authored),
                selection_style: selection_fragment_style(view, state, idx, media, selection_authored),
                placeholder_color: placeholder_fragment_color(view, state, idx, media, placeholder_authored),
            }
        };
        if let Some(layout) = world.get_component_mut::<UILayoutState>(idx) {
            layout.dirty.remove(DirtyFlags::STYLE_DIRTY);
            layout.mark(DirtyFlags::from(damage));
            if old_fixed_cb != new_fixed_cb || DirtyFlags::from(damage).contains(DirtyFlags::LAYOUT_DIRTY) {
                layout.mark(DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
            }
        }
        for cell in collapsed_cells {
            state.mark_local(world, cell, DirtyFlags::PAINT_DIRTY);
        }

        let is_details = world.get::<UIElement>(idx).is_some_and(|el| el.tag == "details");
        for PartStyles { slot, rest, active } in parts {
            let changed = world
                .get_component_mut::<UIPartStyles>(idx)
                .is_some_and(|parts| parts.reconcile(slot, rest, active));
            if changed {
                state.mark_local(world, idx, DirtyFlags::PAINT_DIRTY);
                if slot == PseudoElement::DetailsContent && is_details {
                    for child in ui_children(world, idx) {
                        state.mark_dirty_slot(world, child, DirtyFlags::STYLE_DIRTY);
                    }
                }
            }
        }

        for GeneratedBoxStyles {
            slot,
            generated,
            inline_pseudo,
        } in boxes
        {
            state.reconcile_generated_box(world, idx, slot, generated);
            sync_inline_pseudo_style(world, state, idx, slot, inline_pseudo);
        }

        let mut fragment_dirty = false;
        if let Some(entry) = world.get_component_mut::<UIComputedStyle>(idx) {
            entry.structural_matches = structural;
            if entry.selection_style != selection_style {
                entry.selection_style = selection_style;
                fragment_dirty = true;
            }
            if entry.placeholder_color != placeholder_color {
                entry.placeholder_color = placeholder_color;
                fragment_dirty = true;
            }
        }
        if fragment_dirty {
            state.mark_local(world, idx, DirtyFlags::PAINT_DIRTY);
        }
    }
    super::scroll::propagate_viewport_overflow(
        world,
        state,
        prev_viewport_raw,
        prev_root_overflow,
        &mut clipping_changed,
    );
    if clipping_changed {
        super::scroll::invalidate_extents(world, state);
    }
    resolved
}

/// What a node's new style brings with it, all read from the world as that
/// style left it.
struct RestyleEffects {
    structural: acacia_ui_style::StructuralMatches,
    collapsed_cells: Vec<Entity>,
    parts: Vec<PartStyles>,
    boxes: [GeneratedBoxStyles; 2],
    selection_style: Option<SelectionStyle>,
    placeholder_color: Option<acacia_core::Color>,
}

struct PartStyles {
    slot: PseudoElement,
    rest: Option<ComputedStyle>,
    active: Option<(PseudoState, ComputedStyle)>,
}

/// The style of the box `slot` generates, or of the inline text that stands
/// in for the box.
struct GeneratedBoxStyles {
    slot: PseudoElement,
    generated: Option<ComputedStyle>,
    inline_pseudo: Option<ComputedStyle>,
}

fn part_styles(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    node: Entity,
    media: MediaEnvironment,
    parts_authored: &[(PseudoElement, bool)],
) -> Vec<PartStyles> {
    parts_authored
        .iter()
        .map(|&(slot, authored)| {
            let part_state = view.part_state(node, slot);
            let rest = authored_pseudo_style(view, state, node, slot, PseudoState::empty(), media, authored);
            let active = if !part_state.is_empty() {
                authored_pseudo_style(view, state, node, slot, part_state, media, authored)
                    .filter(|style| rest.as_ref() != Some(style))
                    .map(|style| (part_state, style))
            } else {
                None
            };
            PartStyles { slot, rest, active }
        })
        .collect()
}

fn generated_box_styles(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    node: Entity,
    media: MediaEnvironment,
    boxes_authored: [bool; 2],
) -> [GeneratedBoxStyles; 2] {
    let is_inline_formatted = state.inline_layout.formats(node);
    let owner_in_flex_grid = crate::systems::geometry::stacking::owner_makes_pseudo_flex_or_grid_item(view, node);
    [0, 1].map(|index| {
        let slot = PseudoElement::BOXES[index];
        let resolved = file_selector_button(view, state, node, slot, media).or_else(|| {
            authored_pseudo_style(
                view,
                state,
                node,
                slot,
                PseudoState::empty(),
                media,
                boxes_authored[index],
            )
        });
        let fits_inline = resolved.as_ref().is_some_and(|style| {
            crate::systems::geometry::stacking::pseudo_fits_inline_text_only(style, owner_in_flex_grid)
        });
        let (generated, inline_pseudo) = if is_inline_formatted && fits_inline {
            (None, resolved)
        } else {
            (resolved, None)
        };
        GeneratedBoxStyles {
            slot,
            generated,
            inline_pseudo,
        }
    })
}

fn selection_fragment_style(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    node: Entity,
    media: MediaEnvironment,
    authored: bool,
) -> Option<SelectionStyle> {
    if !authored || !view.is_element(node) {
        return None;
    }
    let element_style = view.try_style(node)?;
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

fn placeholder_fragment_color(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    node: Entity,
    media: MediaEnvironment,
    authored: bool,
) -> Option<acacia_core::Color> {
    if !authored || !view.is_element(node) {
        return None;
    }
    let element_style = view.try_style(node)?;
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

fn authored_pseudo_style(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    node: Entity,
    slot: PseudoElement,
    part_state: PseudoState,
    media: MediaEnvironment,
    authored: bool,
) -> Option<ComputedStyle> {
    if !authored || !view.is_element(node) {
        return None;
    }
    let element_style = view.try_style(node)?;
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

fn file_selector_button(
    view: UITreeView<'_, '_>,
    state: &MountedUIInstance,
    node: Entity,
    slot: PseudoElement,
    media: MediaEnvironment,
) -> Option<ComputedStyle> {
    if slot != PseudoElement::Before || !crate::systems::controls::file::is_file(view, node) {
        return None;
    }
    let containers = Containers::stored(view);
    let mut style = StyleResolver::resolve_owned_box(
        &view,
        node,
        PseudoElement::FileSelectorButton,
        true,
        view.try_style(node)?,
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
    world: &mut World,
    state: &mut MountedUIInstance,
    node: Entity,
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
    state.mark_local(world, node, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
}

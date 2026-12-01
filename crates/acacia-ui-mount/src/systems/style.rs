mod relations;
mod restyle;
mod structure;
pub(crate) use relations::RelationIndex;
pub(crate) use structure::restyle_structural_readers;

use acacia_app::Time;
use acacia_ecs::{Resource, World};
use acacia_loader::AssetServer;
use acacia_ui_api::{UiEventId, UiEventKey, UiEventPhase};
use acacia_ui_layout::{DirtyFlags, computed_to_taffy};
use acacia_ui_style::{
    ComputedStyle, Display, HoverKind, MediaEnvironment, PointerPrecision, Position, PseudoElement, StyleContext,
    StyleResolver, Viewport, any_rule_targets, damage_between,
};

use restyle::{
    restyle_custom_property_readers, restyle_inherited_font_size, restyle_root_font_size_readers,
    restyle_surface_readers,
};

use crate::containers::Containers;
use crate::css_loader::CascadingStyleSheets;
use crate::mounted::{MountedUiInstance, SelectionStyle, UiDocumentStore};
use crate::transition;

use super::animation as animations;
use super::motion_events;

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

pub fn ui_style_resolution_system(world: &mut World) {
    let preferences = world
        .get_resource::<UiMediaPreferences>()
        .map_or_else(UiMediaPreferences::default, |preferences| *preferences);
    let frame_context = super::ui_frame_context(world);

    let resources = world.resources();
    let time = resources.borrow::<Time>();
    let Some(mut store) = resources.borrow_mut::<UiDocumentStore>() else {
        return;
    };
    for (_entity, state) in store.iter_mut() {
        // A canvas whose viewport is not known yet is laid out in nothing, and
        // hundredths of nothing are nothing. The size is recorded either way,
        // so the values that read it are resolved again once it is known.
        state.settle_layout_structure();
        let media = media_for_canvas(state, &frame_context, preferences);
        let time_secs = super::clock_time_secs(time.as_deref(), state.clock);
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

pub fn settle_pending_styles(state: &mut MountedUiInstance) {
    resolve_styles_for_canvas(
        state,
        state.last_style_environment.unwrap_or_default(),
        state.last_style_time_secs,
    );
}

pub fn resolve_styles_for_canvas(state: &mut MountedUiInstance, media: MediaEnvironment, time_secs: f64) {
    if !state.pending_layout_structure.is_empty() {
        state.ensure_layout_nodes();
    }
    restyle_structural_readers(state);
    state.last_style_time_secs = time_secs;
    if state.last_style_environment != Some(media) {
        let previous = state.last_style_environment.replace(media);
        restyle_surface_readers(state, previous, media);
    }
    loop {
        let resolved = resolve_dirty_styles(state, media, time_secs);
        // Display can move a span-only block between paragraph and flex/grid
        // layout. Retain generated boxes while reconciling the new ownership.
        if !super::inline_layout::queue_moved_ownership(state, &resolved) {
            break;
        }
        state.settle_layout_structure();
    }
}

fn resolve_dirty_styles(state: &mut MountedUiInstance, media: MediaEnvironment, time_secs: f64) -> Vec<u32> {
    let mut resolved = Vec::new();
    let node_count = state.node_count();
    let mut clipping_changed = false;
    // Resolving a fragment costs a cascade of its own, so a document nobody
    // wrote a `::selection` rule in is asked this once rather than paying for
    // a resolve per element that could only ever answer with nothing.
    let selection_authored = any_rule_targets(&state.stylesheets, PseudoElement::Selection);
    // The same question for the two slots that are boxes, asked once each so a
    // document that derives no box never resolves one.
    let boxes_authored = PseudoElement::BOXES.map(|slot| any_rule_targets(&state.stylesheets, slot));
    for i in 0..node_count {
        let idx = i as u32;
        if !state.nodes[i].dirty.intersects(DirtyFlags::STYLE_DIRTY) {
            continue;
        }

        resolved.push(idx);

        #[cfg(any(test, feature = "test-support"))]
        crate::test_support::record(crate::test_support::Work::Style(idx));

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
            computed.position = Position::Absolute;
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

        // Detect transitions before overwriting the style. A style that
        // declares no movement is still asked about a node that is moving,
        // because what a restyle stops declaring is what stops.
        if acacia_ui_style::declares_movement(&computed) || state.transitions.contains_key(&idx) {
            let mut active = state.transitions.remove(&idx).unwrap_or_default();
            let stopped = transition::detect_transitions_where(
                &old_style,
                &computed,
                &mut active,
                time_secs,
                media.reduced_motion,
                |target| match target {
                    acacia_ui_style::AnimationTarget::Longhand(id) => !state.nodes[i].immediate_styles.contains(id),
                    acacia_ui_style::AnimationTarget::MaterialProperty(name) => {
                        !state.nodes[i].holds_material_property(name)
                    }
                },
            );
            if !active.is_empty() {
                state.transitions.insert(idx, active);
            }
            // A movement that began is over once a restyle stops it: it ended
            // if it had reached its end value, and was cancelled if not.
            for movement in stopped.iter().filter(|movement| movement.begun()) {
                let held = match &movement.segment.target {
                    acacia_ui_style::AnimationTarget::Longhand(id) => state.nodes[i].immediate_styles.contains(id),
                    acacia_ui_style::AnimationTarget::MaterialProperty(name) => {
                        state.nodes[i].holds_material_property(name)
                    }
                };
                if !held && motion_events::heard(state.dom(), idx, UiEventId::Transition) {
                    let phase = match movement.finished(time_secs) {
                        true => UiEventPhase::End,
                        false => UiEventPhase::Cancel,
                    };
                    let key = UiEventKey::transition(movement.segment.target.event_property(), phase);
                    motion_events::owe(state, idx, key);
                }
            }
        }

        // The animations the element declares are mounted from the style the
        // cascade settled, so what they move from is what it says.
        animations::mount_for_node(state, idx, &computed, media, time_secs);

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
        let damage = damage_between(&old_style, &computed);
        structure::restyle_inherited_inputs(state, idx, &old_style, &computed);
        clipping_changed |= old_style.overflow() != computed.overflow();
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
        if DirtyFlags::from(damage).contains(DirtyFlags::LAYOUT_DIRTY) {
            state.nodes[i].mark(DirtyFlags::PAINT_DIRTY);
        }

        let taffy_style = computed_to_taffy(&state.nodes[i].computed_style);
        if let Some(taffy_id) = state.nodes[i].taffy_node {
            state.layout_tree.set_style(taffy_id, taffy_style);
        }

        // An element's derived boxes inherit from the style just stored, so
        // they are resolved exactly when it is and never on their own.
        for (slot, authored) in PseudoElement::BOXES.into_iter().zip(boxes_authored) {
            let generated = generated_style(state, idx, slot, media, authored);
            state.reconcile_generated_box(idx, slot, generated);
        }

        // `::selection` is derived the same way and is not a box: it says what
        // the selected run of this element's text is drawn in, so it changes
        // what the element paints and nothing about where anything sits.
        let selection_style = selection_fragment_style(state, idx, media, selection_authored);
        if state.nodes[i].selection_style != selection_style {
            state.nodes[i].selection_style = selection_style;
            state.nodes[i].mark(DirtyFlags::PAINT_DIRTY);
        }
    }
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

/// The computed style of one derived box of `node`, or `None` when no rule
/// derives a box there.
///
/// The box inherits from the element it hangs off, so it is resolved against
/// the style just stored on that element and against nothing else. Three
/// things answer `None` before any rule is weighed: a document where no rule
/// names this slot at all, a text node, which is content rather than a box
/// that could hold any, and an element whose boxes the inline layout formats.
///
/// That last one is a limit rather than a rule of CSS. An element with text
/// children hands its content to an anonymous inline formatting context and an
/// element inside one contributes fragments, so in neither is there a place
/// among the owner's layout children for a derived box to take -- and putting
/// one beside the whole context would draw a block where CSS asks for a piece
/// of the line. Deriving one into the line is the inline formatter's work and
/// is not done here.
fn generated_style(
    state: &MountedUiInstance,
    node: u32,
    slot: PseudoElement,
    media: MediaEnvironment,
    authored: bool,
) -> Option<ComputedStyle> {
    if !authored
        || !state.dom().nodes[node as usize].is_element()
        || (state.inline_layout.formats(node)
            && (state.inline_layout.manages(node)
                || !super::inline_layout::span_paragraph_candidate(state.view(), node)))
    {
        return None;
    }
    let element_style = &state.nodes[node as usize].computed_style;
    let containers = Containers::stored(state.dom(), &state.nodes);
    StyleResolver::resolve_pseudo_element(
        &state.view(),
        node,
        slot,
        element_style,
        &state.stylesheets,
        StyleContext {
            media,
            containers: &containers,
        },
    )
}

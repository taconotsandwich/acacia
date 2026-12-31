use std::collections::HashSet;
use std::sync::Arc;

use acacia_ecs::World;
use acacia_text::{TextComposition, TextFieldOp, TextFieldPolicy, TextFieldState};
use acacia_ui_layout::DirtyFlags;

use super::{UISnapshotError, address, invalid, model::*};
use crate::components::{UICanvasCollections, UIComputedStyle, UIControlState, UIElement, UILayoutState, UIText};
use crate::ecs_dom::{UIWorldViews, collect_pre_order, ui_parent};
use crate::mounted::project::ProjectionGeometry;
use crate::{MountedUIInstance, UIFocusModality, UIFocusScopeFrame};

pub fn restore(world: &mut World, previous: &mut MountedUIInstance, snapshot: Snapshot) -> Result<(), UISnapshotError> {
    let asset = snapshot.document.to_node_asset().map_err(invalid)?;
    let ui_document = Arc::new(snapshot.document.clone());
    let mut state = crate::systems::canvas_sync::build_canvas_state_from_parsed(
        world,
        previous.canvas,
        Arc::new(asset),
        ui_document,
        snapshot.document_key.as_deref(),
        crate::systems::UICanvasBuildConfig::from_state(previous),
    );
    state.adopt_identity_of(previous);
    state.physical_size_scale = previous.physical_size_scale;
    let result = populate(world, previous, &mut state, snapshot);
    match result {
        Ok(()) => {
            previous.unmount(world);
            *previous = state;
            Ok(())
        }
        Err(error) => {
            state.unmount(world);
            Err(error)
        }
    }
}

fn populate(
    world: &mut World,
    previous: &MountedUIInstance,
    state: &mut MountedUIInstance,
    snapshot: Snapshot,
) -> Result<(), UISnapshotError> {
    restore_bindings(world, state, &snapshot)?;
    let mut addresses = HashSet::new();
    for node in &snapshot.nodes {
        if !addresses.insert(node.address.clone()) {
            return Err(invalid("duplicate presentation node"));
        }
        validate_node(node)?;
        if matches!(node.address, Address::Authored(_)) {
            apply_node(world, state, node)?;
        }
    }
    if state
        .authored_nodes
        .iter()
        .filter_map(|&entity| address::node_id_of(world, entity))
        .any(|id| !addresses.contains(&Address::Authored(id)))
    {
        return Err(invalid("snapshot is missing an authored node"));
    }
    restore_collections(world, state, &snapshot)?;
    for entity in collect_pre_order(world, state.root()) {
        if address::capture(world, state, entity).is_some_and(|id| !addresses.contains(&id)) {
            return Err(invalid("snapshot is missing a projected node"));
        }
    }
    for node in &snapshot.nodes {
        apply_node(world, state, node)?;
    }
    restore_popups(world, state, &snapshot.popups)?;
    // Opening a select popup seeds its provisional choice. The source choice
    // is applied afterward so keyboard navigation is mirrored exactly.
    for node in &snapshot.nodes {
        apply_node(world, state, node)?;
    }
    state.focused_node = snapshot
        .focus
        .as_ref()
        .map(|id| address::resolve(world, state, id))
        .transpose()?;
    state.logical_focus = snapshot
        .logical_focus
        .as_ref()
        .map(|focus| address::restore_logical_focus(world, state, focus))
        .transpose()?;
    state.hovered_node = snapshot
        .hover
        .as_ref()
        .map(|id| address::resolve(world, state, id))
        .transpose()?;
    if let Some(target) = state.hovered_node {
        let mut chain = Vec::new();
        let mut current = Some(target);
        while let Some(node) = current {
            if !world.get::<UIElement>(node).is_some_and(|el| el.is_select_picker) {
                chain.push(node);
            }
            current = ui_parent(world, state.root(), node);
        }
        chain.reverse();
        state.hovered_chain = chain;
    }
    state.focus_visible = snapshot.focus_visible;
    state.focus_modality = match snapshot.focus_modality {
        FocusModality::Pointer => UIFocusModality::Pointer,
        FocusModality::Keyboard => UIFocusModality::Keyboard,
        FocusModality::Programmatic => UIFocusModality::Programmatic,
    };
    state.focus_scopes = snapshot
        .focus_scopes
        .iter()
        .map(|(scope, restore)| {
            Ok(UIFocusScopeFrame {
                scope: address::resolve(world, state, scope)?,
                restore: restore
                    .as_ref()
                    .map(|id| address::resolve(world, state, id))
                    .transpose()?,
            })
        })
        .collect::<Result<_, UISnapshotError>>()?;
    restore_fields(world, state, &snapshot.fields)?;
    let mut seen_opacity = HashSet::new();
    for (id, opacity) in snapshot.opacity {
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err(invalid("invalid compositor opacity"));
        }
        let node = address::resolve(world, state, &id)?;
        if !seen_opacity.insert(node) {
            return Err(invalid("duplicate compositor opacity"));
        }
        if let Some(mut style) = world.get_component_mut::<UIComputedStyle>(node) {
            style.set_compositor_opacity(Some(opacity));
        }
    }
    if previous.external_css_keys == state.external_css_keys {
        state.external_stylesheets.clone_from(&previous.external_stylesheets);
        state.css_handles.clone_from(&previous.css_handles);
        state.css_asset_orders.clone_from(&previous.css_asset_orders);
        state.pending_css_keys.clone_from(&previous.pending_css_keys);
        state.place_external_stylesheets();
    }
    state.pending_scroll_anchors = None;
    state.needs_full_rebuild = true;
    Ok(())
}

fn restore_bindings(
    world: &mut World,
    state: &mut MountedUIInstance,
    snapshot: &Snapshot,
) -> Result<(), UISnapshotError> {
    if snapshot.bindings.len() != state.bindings.len() {
        return Err(invalid("snapshot binding table differs from the compiled asset"));
    }
    for (index, value) in snapshot.bindings.iter().enumerate() {
        if let Some(value) = value {
            crate::set_presentation_binding(world, state, state.declarations.binding_slots[index].id, value.clone())
                .map_err(|error| invalid(format!("invalid snapshot binding: {error:?}")))?;
        }
    }
    Ok(())
}

fn restore_collections(
    world: &mut World,
    state: &mut MountedUIInstance,
    snapshot: &Snapshot,
) -> Result<(), UISnapshotError> {
    let mut collections = HashSet::new();
    for (id, records) in &snapshot.collections {
        if !collections.insert(*id) {
            return Err(invalid("duplicate snapshot collection"));
        }
        crate::presentation::collection::validate(world, state, *id, records)
            .map_err(|error| invalid(format!("invalid snapshot collection: {error:?}")))?;
        state.write_collection_records(*id, records.clone());
        if let Some(mut ecs_collections) = world.get_component_mut::<UICanvasCollections>(state.canvas) {
            ecs_collections.set_records(*id, records.clone());
        }
    }
    if state
        .collection_views
        .iter()
        .any(|view| !collections.contains(&view.collection))
        || snapshot.projections.len() != state.collection_views.len()
    {
        return Err(invalid("snapshot does not cover the compiled collection views"));
    }
    let mut views = HashSet::new();
    let definitions = Arc::clone(&state.collection_views);
    let templates = Arc::clone(&state.item_templates);
    for view in &snapshot.projections {
        if !views.insert(view.view) {
            return Err(invalid("duplicate snapshot projection"));
        }
        let element = address::authored(world, state, view.view)?;
        let index = definitions
            .iter()
            .position(|definition| definition.element == element)
            .ok_or_else(|| invalid("snapshot projection is not a compiled view"))?;
        let definition = &definitions[index];
        let records = state
            .collection_records(definition.collection)
            .unwrap_or_default()
            .to_vec();
        let mut expanded = HashSet::new();
        for key in &view.expanded {
            if !expanded.insert(key) || !records.iter().any(|record| record.parent.as_ref() == Some(key)) {
                return Err(invalid("invalid expanded record"));
            }
        }
        let mut heights = HashSet::new();
        if view.heights.iter().any(|(key, height)| {
            !heights.insert(key)
                || !records.iter().any(|record| &record.key == key)
                || !height.is_finite()
                || *height <= 0.0
        }) || !finite_nonnegative(&view.viewport)
            || !finite_nonnegative(&[view.gap, view.origin])
        {
            return Err(invalid("invalid measured projection geometry"));
        }
        if let Some((field, _)) = view.sort
            && !state.tables.iter().any(|table| {
                table.view == element
                    && table
                        .columns
                        .iter()
                        .any(|column| column.field == field && column.sortable)
            })
        {
            return Err(invalid("invalid table sort field"));
        }
        let projection = state.collections.projection_mut(index).expect("compiled projection");
        if view
            .selection_anchor
            .as_ref()
            .is_some_and(|key| !records.iter().any(|record| &record.key == key))
        {
            return Err(invalid("selection anchor names no collection record"));
        }
        projection.selection_anchor.clone_from(&view.selection_anchor);
        projection.expanded.clone_from(&view.expanded);
        projection.sort = view.sort;
        projection.rows.heights.clone_from(&view.heights);
        projection.rows.width = view.viewport[0];
        projection.rows.height = view.viewport[1];
        projection.rows.gap = view.gap;
        projection.rows.origin = view.origin;
        projection.rows.prefixes();
        state.project_view(
            world,
            index,
            element,
            &templates[definition.template as usize],
            &records,
            Some(ProjectionGeometry {
                viewport: view.viewport,
                gap: view.gap,
                origin: view.origin,
            }),
        );
    }
    state.rebuild_layout_scaffold(world);
    Ok(())
}

fn validate_node(node: &Node) -> Result<(), UISnapshotError> {
    let selection = &node.selection;
    if !finite_nonnegative(&node.scroll_offset)
        || !node.typed_at.is_finite()
        || crate::PseudoState::from_bits(node.pseudo_state).is_none()
        || selection
            .index
            .is_some_and(|index| index < 0 || !selection.keys.is_empty())
        || selection.keys.iter().collect::<HashSet<_>>().len() != selection.keys.len()
        || node.custom_states.iter().any(String::is_empty)
        || node.custom_states.iter().collect::<HashSet<_>>().len() != node.custom_states.len()
        || node.values.iter().map(|(key, _)| key).collect::<HashSet<_>>().len() != node.values.len()
        || node.removed.iter().collect::<HashSet<_>>().len() != node.removed.len()
        || node
            .removed
            .iter()
            .any(|name| node.values.iter().any(|(key, _)| key == name))
    {
        return Err(invalid("invalid mounted presentation state"));
    }
    Ok(())
}

fn apply_node(world: &mut World, state: &mut MountedUIInstance, snapshot: &Node) -> Result<(), UISnapshotError> {
    let entity = address::resolve(world, state, &snapshot.address)?;
    if !world.is_alive(entity) {
        return Err(invalid("snapshot node is not live"));
    }
    if let Some(mut el) = world.get_component_mut::<UIElement>(entity) {
        el.values.clone_from(&snapshot.values);
        el.removed.clone_from(&snapshot.removed);
        el.text.clone_from(&snapshot.text);
        el.classes.clone_from(&snapshot.classes);
        el.custom_states = snapshot
            .custom_states
            .iter()
            .map(|name| crate::intern_custom_state(name))
            .collect();
        el.custom_states.sort_unstable();
        el.table_sort = snapshot.table_sort;
    } else if let Some(mut text) = world.get_component_mut::<UIText>(entity) {
        text.runtime.clone_from(&snapshot.text);
    }
    if let Some(mut control) = world.get_component_mut::<UIControlState>(entity) {
        control.selection.clone_from(&snapshot.selection);
        control.select.active.clone_from(&snapshot.active);
        control.select.prefix.clone_from(&snapshot.prefix);
        control.select.typed_at = snapshot.typed_at;
        control.pseudo_state = crate::PseudoState::from_bits(snapshot.pseudo_state).expect("validated pseudo state");
    }
    if let Some(mut layout) = world.get_component_mut::<UILayoutState>(entity) {
        layout.set_scroll_offset(snapshot.scroll_offset);
        layout.mark(DirtyFlags::all());
    }
    Ok(())
}

fn restore_popups(world: &mut World, state: &mut MountedUIInstance, popups: &[Popup]) -> Result<(), UISnapshotError> {
    let mut open = HashSet::new();
    let identities = popups
        .iter()
        .map(|popup| {
            Ok((
                address::resolve(world, state, &popup.node)?,
                popup
                    .owner
                    .as_ref()
                    .map(|id| address::resolve(world, state, id))
                    .transpose()?,
            ))
        })
        .collect::<Result<Vec<_>, UISnapshotError>>()?;
    for &(node, mut owner) in &identities {
        if !open.insert(node) {
            return Err(invalid("duplicate snapshot popup"));
        }
        let mut depth = 0;
        while let Some(parent) = owner {
            if parent == node || depth >= identities.len() {
                return Err(invalid("cyclic popup ownership"));
            }
            owner = identities
                .iter()
                .find(|(node, _)| *node == parent)
                .and_then(|(_, owner)| *owner);
            depth += 1;
        }
    }
    for popup in popups {
        let node = address::resolve(world, state, &popup.node)?;
        let owner = popup
            .owner
            .as_ref()
            .map(|id| address::resolve(world, state, id))
            .transpose()?;
        let anchor = match &popup.anchor {
            Anchor::Element(id) => crate::UIPopupAnchor::Element(address::resolve(world, state, id)?),
            Anchor::Point(point) if point.iter().all(|value| value.is_finite()) => crate::UIPopupAnchor::Point(*point),
            Anchor::Point(_) => return Err(invalid("invalid popup anchor")),
        };
        if !popup.offset.is_finite() {
            return Err(invalid("invalid popup placement"));
        }
        let placement = acacia_ui_api::UIPopupPlacement {
            side: acacia_ui_api::UIPopupSide::from_u32(popup.side).ok_or_else(|| invalid("invalid popup side"))?,
            alignment: acacia_ui_api::UIPopupAlignment::from_u32(popup.alignment)
                .ok_or_else(|| invalid("invalid popup alignment"))?,
            offset: acacia_ui_api::UILengthPercentage {
                value: popup.offset,
                unit: acacia_ui_api::UILengthPercentageUnit::from_u32(popup.offset_unit)
                    .ok_or_else(|| invalid("invalid popup offset unit"))?,
            },
        };
        state.open_popup_owned(
            world,
            node,
            anchor,
            placement,
            crate::UIPopupBehavior {
                modal: popup.modal,
                dismiss_on_click_away: popup.dismiss_on_click_away,
                dismiss_on_escape: popup.dismiss_on_escape,
            },
            owner,
        );
    }
    Ok(())
}

fn restore_fields(world: &mut World, state: &mut MountedUIInstance, fields: &[Field]) -> Result<(), UISnapshotError> {
    let mut seen = HashSet::new();
    for field in fields {
        let node = address::resolve(world, state, &field.address)?;
        if !seen.insert(node) {
            return Err(invalid("duplicate snapshot text field"));
        }
        let value = {
            let views = UIWorldViews::new(world);
            views.tree(state).value(node, "value").unwrap_or_default().to_owned()
        };
        let affinity = if field.upstream {
            acacia_text::TextAffinity::Upstream
        } else {
            acacia_text::TextAffinity::Downstream
        };
        let mut restored = TextFieldState::default();
        for (offset, extend) in [(field.anchor, false), (field.caret, true)] {
            if acacia_text::clamp_grapheme_boundary(&value, offset) != offset {
                return Err(invalid("field selection is not a text boundary"));
            }
            restored.apply(
                &value,
                TextFieldPolicy::default(),
                TextFieldOp::Place {
                    offset,
                    affinity,
                    extend,
                },
            );
        }
        if let Some((preedit, selection)) = &field.composition {
            let composition = TextComposition::new(preedit, *selection);
            if composition.selection != *selection {
                return Err(invalid("invalid composition selection"));
            }
            restored.apply(
                &value,
                TextFieldPolicy::default(),
                TextFieldOp::Compose(Some(&composition)),
            );
        }
        if let Some(mut control) = world.get_component_mut::<UIControlState>(node) {
            control.text_field = Some(restored);
        }
    }
    Ok(())
}

fn finite_nonnegative(values: &[f32]) -> bool {
    values.iter().all(|value| value.is_finite() && *value >= 0.0)
}

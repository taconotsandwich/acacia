use std::collections::HashSet;
use std::sync::Arc;

use acacia_core::AssetId;
use acacia_loader::{AssetLoader, LoadContext};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_text::{TextComposition, TextFieldOp, TextFieldPolicy, TextFieldState};

use super::{UiSnapshotError, address, invalid, model::*};
use crate::mounted::project::ProjectionGeometry;
use crate::{CompiledUiDocumentLoader, MountedUiInstance, UiFocusModality, UiFocusScopeFrame};

pub(super) fn restore(
    previous: &mut MountedUiInstance,
    snapshot: Snapshot,
) -> Result<(), UiSnapshotError> {
    let document = CompiledUiDocumentLoader
        .load(&snapshot.document, &mut LoadContext::new(AssetId::NIL))
        .map_err(invalid)?;
    let mut state = crate::systems::build_canvas_state_from_doc(
        &document,
        snapshot.document_key.as_deref(),
        crate::systems::UICanvasBuildConfig::from_state(previous),
    );
    state.adopt_identity_of(previous);
    state.physical_size_scale = previous.physical_size_scale;
    restore_bindings(&mut state, &snapshot)?;
    let mut addresses = HashSet::new();
    for node in &snapshot.nodes {
        if !addresses.insert(node.address.clone()) {
            return Err(invalid("duplicate presentation node"));
        }
        validate_node(node)?;
        if matches!(node.address, Address::Authored(_)) {
            apply_node(&mut state, node)?;
        }
    }
    if state
        .compiled_nodes
        .iter()
        .any(|id| !addresses.contains(&Address::Authored(*id)))
    {
        return Err(invalid("snapshot is missing an authored node"));
    }
    restore_collections(&mut state, &snapshot)?;
    for node in 0..state.nodes.len() as u32 {
        if address::capture(&state, node).is_some_and(|id| !addresses.contains(&id)) {
            return Err(invalid("snapshot is missing a projected node"));
        }
    }
    for node in &snapshot.nodes {
        apply_node(&mut state, node)?;
    }
    restore_popups(&mut state, &snapshot.popups)?;
    // Opening a select popup seeds its provisional choice. The source choice
    // is applied afterward so keyboard navigation is mirrored exactly.
    for node in &snapshot.nodes {
        apply_node(&mut state, node)?;
    }
    state.focused_node = snapshot
        .focus
        .as_ref()
        .map(|id| address::resolve(&state, id))
        .transpose()?;
    state.logical_focus = snapshot
        .logical_focus
        .as_ref()
        .map(|focus| address::restore_logical_focus(&state, focus))
        .transpose()?;
    state.hovered_node = snapshot
        .hover
        .as_ref()
        .map(|id| address::resolve(&state, id))
        .transpose()?;
    state.focus_visible = snapshot.focus_visible;
    state.focus_modality = match snapshot.focus_modality {
        FocusModality::Pointer => UiFocusModality::Pointer,
        FocusModality::Keyboard => UiFocusModality::Keyboard,
        FocusModality::Programmatic => UiFocusModality::Programmatic,
    };
    state.focus_scopes = snapshot
        .focus_scopes
        .iter()
        .map(|(scope, restore)| {
            Ok(UiFocusScopeFrame {
                scope: address::resolve(&state, scope)?,
                restore: restore
                    .as_ref()
                    .map(|id| address::resolve(&state, id))
                    .transpose()?,
            })
        })
        .collect::<Result<_, UiSnapshotError>>()?;
    restore_fields(&mut state, &snapshot.fields)?;
    for (id, opacity) in snapshot.opacity {
        if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            return Err(invalid("invalid compositor opacity"));
        }
        let node = address::resolve(&state, &id)?;
        if state.compositor_opacity.insert(node, opacity).is_some() {
            return Err(invalid("duplicate compositor opacity"));
        }
    }
    if previous.external_css_keys == state.external_css_keys {
        state
            .external_stylesheets
            .clone_from(&previous.external_stylesheets);
        state.css_handles.clone_from(&previous.css_handles);
        state
            .css_asset_orders
            .clone_from(&previous.css_asset_orders);
        state
            .pending_css_keys
            .clone_from(&previous.pending_css_keys);
        state
            .stylesheets
            .extend(state.external_stylesheets.iter().filter_map(Clone::clone));
    }
    state.pending_scroll_anchors = None;
    state.needs_full_rebuild = true;
    *previous = state;
    Ok(())
}

fn restore_bindings(
    state: &mut MountedUiInstance,
    snapshot: &Snapshot,
) -> Result<(), UiSnapshotError> {
    if snapshot.bindings.len() != state.bindings.len() {
        return Err(invalid(
            "snapshot binding table differs from the compiled asset",
        ));
    }
    for (index, value) in snapshot.bindings.iter().enumerate() {
        if let Some(value) = value {
            crate::set_presentation_binding(state, state.binding_slots[index].id, value.clone())
                .map_err(|error| invalid(format!("invalid snapshot binding: {error:?}")))?;
        }
    }
    Ok(())
}

fn restore_collections(
    state: &mut MountedUiInstance,
    snapshot: &Snapshot,
) -> Result<(), UiSnapshotError> {
    let mut collections = HashSet::new();
    for (id, records) in &snapshot.collections {
        if !collections.insert(*id) {
            return Err(invalid("duplicate snapshot collection"));
        }
        crate::presentation::collection::validate(state, *id, records)
            .map_err(|error| invalid(format!("invalid snapshot collection: {error:?}")))?;
        state.write_collection_records(*id, records.clone());
    }
    if state
        .collection_views
        .iter()
        .any(|view| !collections.contains(&view.collection))
        || snapshot.projections.len() != state.collection_views.len()
    {
        return Err(invalid(
            "snapshot does not cover the compiled collection views",
        ));
    }
    let mut views = HashSet::new();
    let definitions = Arc::clone(&state.collection_views);
    let templates = Arc::clone(&state.item_templates);
    for view in &snapshot.projections {
        if !views.insert(view.view) {
            return Err(invalid("duplicate snapshot projection"));
        }
        let element = address::authored(state, view.view)?;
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
            if !expanded.insert(key)
                || !records
                    .iter()
                    .any(|record| record.parent.as_ref() == Some(key))
            {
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
        let projection = state
            .collections
            .projection_mut(index)
            .expect("compiled projection");
        if view
            .selection_anchor
            .as_ref()
            .is_some_and(|key| !records.iter().any(|record| &record.key == key))
        {
            return Err(invalid("selection anchor names no collection record"));
        }
        projection
            .selection_anchor
            .clone_from(&view.selection_anchor);
        projection.expanded.clone_from(&view.expanded);
        projection.sort = view.sort;
        projection.rows.heights.clone_from(&view.heights);
        projection.rows.width = view.viewport[0];
        projection.rows.height = view.viewport[1];
        projection.rows.gap = view.gap;
        projection.rows.origin = view.origin;
        projection.rows.prefixes();
        state.project_view(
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
    state.rebuild_layout_scaffold();
    Ok(())
}

fn validate_node(node: &Node) -> Result<(), UiSnapshotError> {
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
        || node
            .values
            .iter()
            .map(|(key, _)| key)
            .collect::<HashSet<_>>()
            .len()
            != node.values.len()
    {
        return Err(invalid("invalid mounted presentation state"));
    }
    Ok(())
}

fn apply_node(state: &mut MountedUiInstance, snapshot: &Node) -> Result<(), UiSnapshotError> {
    let index = address::resolve(state, &snapshot.address)?;
    let node = &mut state.nodes[index as usize];
    node.values.clone_from(&snapshot.values);
    node.text.clone_from(&snapshot.text);
    node.classes.clone_from(&snapshot.classes);
    node.custom_states = snapshot
        .custom_states
        .iter()
        .map(|name| crate::intern_custom_state(name))
        .collect();
    node.custom_states.sort_unstable();
    node.presentation.clone_from(&snapshot.presentation);
    node.visible = snapshot.visible;
    node.selection.clone_from(&snapshot.selection);
    node.select.active.clone_from(&snapshot.active);
    node.select.prefix.clone_from(&snapshot.prefix);
    node.select.typed_at = snapshot.typed_at;
    node.pseudo_state =
        crate::PseudoState::from_bits(snapshot.pseudo_state).expect("validated pseudo state");
    node.scroll_offset = snapshot.scroll_offset;
    node.table_sort = snapshot.table_sort;
    node.mark(DirtyFlags::all());
    Ok(())
}

fn restore_popups(state: &mut MountedUiInstance, popups: &[Popup]) -> Result<(), UiSnapshotError> {
    let mut open = HashSet::new();
    let identities = popups
        .iter()
        .map(|popup| {
            Ok((
                address::resolve(state, &popup.node)?,
                popup
                    .owner
                    .as_ref()
                    .map(|id| address::resolve(state, id))
                    .transpose()?,
            ))
        })
        .collect::<Result<Vec<_>, UiSnapshotError>>()?;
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
        let node = address::resolve(state, &popup.node)?;
        let owner = popup
            .owner
            .as_ref()
            .map(|id| address::resolve(state, id))
            .transpose()?;
        let anchor = match &popup.anchor {
            Anchor::Element(id) => crate::UiPopupAnchor::Element(address::resolve(state, id)?),
            Anchor::Point(point) if point.iter().all(|value| value.is_finite()) => {
                crate::UiPopupAnchor::Point(*point)
            }
            Anchor::Point(_) => return Err(invalid("invalid popup anchor")),
        };
        if !popup.offset.is_finite() {
            return Err(invalid("invalid popup placement"));
        }
        let placement = acacia_ui_api::UiPopupPlacement {
            side: acacia_ui_api::UiPopupSide::from_u32(popup.side)
                .ok_or_else(|| invalid("invalid popup side"))?,
            alignment: acacia_ui_api::UiPopupAlignment::from_u32(popup.alignment)
                .ok_or_else(|| invalid("invalid popup alignment"))?,
            offset: acacia_ui_api::UiLengthPercentage {
                value: popup.offset,
                unit: acacia_ui_api::UiLengthPercentageUnit::from_u32(popup.offset_unit)
                    .ok_or_else(|| invalid("invalid popup offset unit"))?,
            },
        };
        state.open_popup_owned(
            node,
            anchor,
            placement,
            crate::UiPopupBehavior {
                modal: popup.modal,
                dismiss_on_click_away: popup.dismiss_on_click_away,
                dismiss_on_escape: popup.dismiss_on_escape,
            },
            owner,
        );
    }
    Ok(())
}

fn restore_fields(state: &mut MountedUiInstance, fields: &[Field]) -> Result<(), UiSnapshotError> {
    for field in fields {
        let node = address::resolve(state, &field.address)?;
        let value = state
            .view()
            .value(node, "value")
            .unwrap_or_default()
            .to_owned();
        let affinity = if field.upstream {
            acacia_ui_text::TextAffinity::Upstream
        } else {
            acacia_ui_text::TextAffinity::Downstream
        };
        let mut restored = TextFieldState::default();
        for (offset, extend) in [(field.anchor, false), (field.caret, true)] {
            if acacia_ui_text::clamp_grapheme_boundary(&value, offset) != offset {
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
        if state.text_fields.insert(node, restored).is_some() {
            return Err(invalid("duplicate snapshot text field"));
        }
    }
    Ok(())
}

fn finite_nonnegative(values: &[f32]) -> bool {
    values
        .iter()
        .all(|value| value.is_finite() && *value >= 0.0)
}

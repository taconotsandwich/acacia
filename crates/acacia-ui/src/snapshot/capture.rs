use super::{address, invalid, model::*, UiSnapshotError, SCHEMA};
use crate::{MountedUiInstance, UiFocusModality, UiPopupAnchor};

pub(super) fn capture(state: &MountedUiInstance) -> Result<Snapshot, UiSnapshotError> {
    let mut collections = Vec::new();
    let mut projections = Vec::new();
    for (index, view) in state.collection_views.iter().enumerate() {
        if !collections.iter().any(|(id, _)| *id == view.collection) {
            collections.push((
                view.collection,
                state
                    .collection_records(view.collection)
                    .unwrap_or_default()
                    .to_vec(),
            ));
        }
        let projection = state
            .collections
            .projection(index)
            .expect("compiled projection");
        projections.push(Projection {
            view: state.compiled_nodes[view.element as usize],
            expanded: projection.expanded.clone(),
            selection_anchor: projection.selection_anchor.clone(),
            sort: projection.sort,
            heights: projection.rows.heights.clone(),
            viewport: [projection.rows.width, projection.rows.height],
            gap: projection.rows.gap,
            origin: projection.rows.origin,
        });
    }
    let nodes = state
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(index, node)| {
            let address = address::capture(state, index as u32)?;
            Some(
                node.custom_states
                    .iter()
                    .map(|id| {
                        crate::custom_state_name(*id)
                            .map(|name| name.to_string())
                            .ok_or_else(|| invalid("unknown custom state"))
                    })
                    .collect::<Result<Vec<_>, _>>()
                    .map(|custom_states| Node {
                        address,
                        values: node.values.clone(),
                        text: node.text.clone(),
                        classes: node.classes.clone(),
                        custom_states,
                        presentation: node.presentation.clone(),
                        visible: node.visible,
                        selection: node.selection.clone(),
                        active: node.select.active.clone(),
                        prefix: node.select.prefix.clone(),
                        typed_at: node.select.typed_at,
                        pseudo_state: node.pseudo_state.bits(),
                        scroll_offset: node.scroll_offset,
                        table_sort: node.table_sort,
                    }),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let popups = state
        .popups
        .iter()
        .map(|popup| {
            Ok(Popup {
                node: address::require(state, popup.node)?,
                anchor: match popup.anchor {
                    UiPopupAnchor::Element(node) => Anchor::Element(address::require(state, node)?),
                    UiPopupAnchor::Point(point) => Anchor::Point(point),
                },
                side: popup.placement.side as u32,
                alignment: popup.placement.alignment as u32,
                offset: popup.placement.offset.value,
                offset_unit: popup.placement.offset.unit as u32,
                modal: popup.behavior.modal,
                dismiss_on_click_away: popup.behavior.dismiss_on_click_away,
                dismiss_on_escape: popup.behavior.dismiss_on_escape,
                owner: popup
                    .owner
                    .map(|node| address::require(state, node))
                    .transpose()?,
            })
        })
        .collect::<Result<Vec<_>, UiSnapshotError>>()?;
    let fields = state
        .text_fields
        .iter()
        .map(|(node, field)| {
            let selection = field.selection();
            Ok(Field {
                address: address::require(state, *node)?,
                anchor: selection.anchor(),
                caret: selection.caret(),
                upstream: selection.affinity() == acacia_ui_text::TextAffinity::Upstream,
                composition: field
                    .composition()
                    .map(|composition| (composition.preedit.clone(), composition.selection)),
            })
        })
        .collect::<Result<_, UiSnapshotError>>()?;
    let focus_scopes = state
        .focus_scopes
        .iter()
        .map(|frame| {
            Ok((
                address::require(state, frame.scope)?,
                frame
                    .restore
                    .map(|node| address::require(state, node))
                    .transpose()?,
            ))
        })
        .collect::<Result<_, UiSnapshotError>>()?;
    let opacity = state
        .compositor_opacity
        .iter()
        .map(|(node, value)| Ok((address::require(state, *node)?, *value)))
        .collect::<Result<_, UiSnapshotError>>()?;
    Ok(Snapshot {
        schema: SCHEMA,
        document: state.document.bytes().to_vec(),
        document_key: state.document_key.clone(),
        bindings: state.bindings.clone(),
        collections,
        projections,
        nodes,
        popups,
        fields,
        focus_scopes,
        opacity,
        focus: state
            .focused_node
            .map(|node| address::require(state, node))
            .transpose()?,
        logical_focus: state
            .logical_focus
            .as_ref()
            .map(|focus| address::capture_logical_focus(state, focus))
            .transpose()?,
        hover: state
            .hovered_node
            .map(|node| address::require(state, node))
            .transpose()?,
        focus_visible: state.focus_visible,
        focus_modality: match state.focus_modality {
            UiFocusModality::Pointer => FocusModality::Pointer,
            UiFocusModality::Keyboard => FocusModality::Keyboard,
            UiFocusModality::Programmatic => FocusModality::Programmatic,
        },
    })
}

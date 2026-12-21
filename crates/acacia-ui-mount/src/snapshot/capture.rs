use acacia_ecs::World;

use super::{SCHEMA, UISnapshotError, address, invalid, model::*};
use crate::ecs_dom::UIWorldViews;
use crate::{MountedUIInstance, UIFocusModality, UIPopupAnchor};

pub fn capture(world: &World, state: &MountedUIInstance) -> Result<Snapshot, UISnapshotError> {
    let mut collections = Vec::new();
    let mut projections = Vec::new();
    for (index, view) in state.collection_views.iter().enumerate() {
        if !collections.iter().any(|(id, _)| *id == view.collection) {
            collections.push((
                view.collection,
                state.collection_records(view.collection).unwrap_or_default().to_vec(),
            ));
        }
        let projection = state.collections.projection(index).expect("compiled projection");
        let view_id = address::compiled_id_of(world, view.element)
            .ok_or_else(|| invalid("collection view has no compiled identity"))?;
        projections.push(Projection {
            view: view_id,
            expanded: projection.expanded.clone(),
            selection_anchor: projection.selection_anchor.clone(),
            sort: projection.sort,
            heights: projection.rows.heights.clone(),
            viewport: [projection.rows.width, projection.rows.height],
            gap: projection.rows.gap,
            origin: projection.rows.origin,
        });
    }
    let views = UIWorldViews::new(world);
    let tree = views.tree(state);
    let mut nodes = Vec::new();
    let mut fields = Vec::new();
    let mut opacity = Vec::new();
    for entity in tree.pre_order() {
        let Some(addr) = address::capture(world, state, entity) else {
            continue;
        };
        let scroll_offset = tree.scroll_offset(entity);
        if let Some(el) = tree.element(entity) {
            let control = tree.control_component(entity);
            let custom_states = el
                .custom_states
                .iter()
                .map(|id| {
                    crate::custom_state_name(*id)
                        .map(|name| name.to_string())
                        .ok_or_else(|| invalid("unknown custom state"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            nodes.push(Node {
                address: addr.clone(),
                values: el.values.clone(),
                removed: el.removed.clone(),
                text: el.text.clone(),
                classes: el.classes.clone(),
                custom_states,
                selection: control.map(|c| c.selection.clone()).unwrap_or_default(),
                active: control.and_then(|c| c.select.active.clone()),
                prefix: control.map(|c| c.select.prefix.clone()).unwrap_or_default(),
                typed_at: control.map_or(0.0, |c| c.select.typed_at),
                pseudo_state: control.map_or(0, |c| c.pseudo_state.bits()),
                scroll_offset,
                table_sort: el.table_sort,
            });
            if let Some(field) = control.and_then(|c| c.text_field.as_ref()) {
                let selection = field.selection();
                fields.push(Field {
                    address: addr.clone(),
                    anchor: selection.anchor(),
                    caret: selection.caret(),
                    upstream: selection.affinity() == acacia_text::TextAffinity::Upstream,
                    composition: field
                        .composition()
                        .map(|composition| (composition.preedit.clone(), composition.selection)),
                });
            }
        } else if let Some(text) = tree.text_component(entity) {
            nodes.push(Node {
                address: addr.clone(),
                values: Vec::new(),
                removed: Vec::new(),
                text: text.runtime.clone(),
                classes: None,
                custom_states: Vec::new(),
                selection: Default::default(),
                active: None,
                prefix: String::new(),
                typed_at: 0.0,
                pseudo_state: 0,
                scroll_offset,
                table_sort: None,
            });
        }
        if let Some(value) = tree.compositor_opacity(entity) {
            opacity.push((addr, value));
        }
    }
    let popups = state
        .popups
        .iter()
        .map(|popup| {
            Ok(Popup {
                node: address::require(world, state, popup.node)?,
                anchor: match popup.anchor {
                    UIPopupAnchor::Element(node) => Anchor::Element(address::require(world, state, node)?),
                    UIPopupAnchor::Point(point) => Anchor::Point(point),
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
                    .map(|node| address::require(world, state, node))
                    .transpose()?,
            })
        })
        .collect::<Result<Vec<_>, UISnapshotError>>()?;
    let focus_scopes = state
        .focus_scopes
        .iter()
        .map(|frame| {
            Ok((
                address::require(world, state, frame.scope)?,
                frame
                    .restore
                    .map(|node| address::require(world, state, node))
                    .transpose()?,
            ))
        })
        .collect::<Result<_, UISnapshotError>>()?;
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
            .map(|node| address::require(world, state, node))
            .transpose()?,
        logical_focus: state
            .logical_focus
            .as_ref()
            .map(|focus| address::capture_logical_focus(world, state, focus))
            .transpose()?,
        hover: state
            .hovered_node
            .map(|node| address::require(world, state, node))
            .transpose()?,
        focus_visible: state.focus_visible,
        focus_modality: match state.focus_modality {
            UIFocusModality::Pointer => FocusModality::Pointer,
            UIFocusModality::Keyboard => FocusModality::Keyboard,
            UIFocusModality::Programmatic => FocusModality::Programmatic,
        },
    })
}

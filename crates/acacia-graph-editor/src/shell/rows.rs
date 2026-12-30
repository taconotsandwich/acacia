use crate::graph_projection::{GraphProjection, GraphPropertyProjection};
use acacia_core::{PortDirection, Rect};
use acacia_editor::{
    presentation::inspector::{ArrayActions, asset_reference_label},
    state::AssetEntry,
};
use acacia_graph::{GraphLiveStatus, GraphNodeLiveState};
use acacia_ui_mount::dom::UICollectionRow;

pub(super) struct Item {
    pub key: String,
    pub row: UICollectionRow,
    pub rect: Rect,
    pub selected: bool,
    pub output: bool,
    pub port: Option<([u8; 3], bool)>,
    pub swatch: Option<[u8; 4]>,
    pub live_status: Option<GraphLiveStatus>,
    pub preview_failed: bool,
}

pub(super) fn items(projection: &GraphProjection, zoom: f32, assets: &[AssetEntry]) -> Vec<Item> {
    let mut items = Vec::new();
    for node in &projection.nodes {
        let key = format!("node:{}", node.id);
        let live_status = node.live.as_ref().map(|live| live.status);
        let preview_failed = node.preview_error.is_some();
        items.push(Item {
            row: with_preview_fields(
                with_live_fields(
                    row(&key, &node.title, &node.kind, "node", None, "", assets),
                    node.live.as_ref(),
                ),
                node.preview_error.as_deref(),
            ),
            key,
            rect: node.rect,
            selected: node.selected,
            output: false,
            port: None,
            swatch: None,
            live_status,
            preview_failed,
        });
        for port in &projection.ports[node.port_start..node.port_start + node.port_count] {
            let key = format!("port:{}", port.id);
            // Slint's port cell keeps its top-left and never draws smaller
            // than 10 screen pixels; its label takes no presses.
            items.push(Item {
                row: with_preview_fields(
                    with_live_fields(
                        row(
                            &key,
                            &port.label,
                            "",
                            "port",
                            None,
                            &format!("{} : {}", port.label, port.type_label),
                            assets,
                        ),
                        None,
                    ),
                    None,
                ),
                key,
                rect: Rect {
                    width: port.rect.width.max(10.0 / zoom),
                    height: port.rect.height.max(10.0 / zoom),
                    ..port.rect
                },
                selected: port.selected,
                output: port.direction == PortDirection::Output,
                port: Some((port.tint, port.connected)),
                swatch: None,
                live_status: None,
                preview_failed: false,
            });
        }
        let rows = &projection.properties[node.prop_start..node.prop_start + node.prop_count];
        items.extend(rows.iter().map(|row| property_item(row, assets)));
    }
    // A selected edge's fields stand on a card above the nodes.
    for panel in &projection.edge_panels {
        let key = format!("edge:{}", panel.id);
        items.push(Item {
            row: with_preview_fields(
                with_live_fields(row(&key, &panel.title, &panel.kind, "node", None, "", assets), None),
                None,
            ),
            key,
            rect: panel.rect,
            selected: true,
            output: false,
            port: None,
            swatch: None,
            live_status: None,
            preview_failed: false,
        });
        let rows = &projection.properties[panel.prop_start..panel.prop_start + panel.prop_count];
        items.extend(rows.iter().map(|row| property_item(row, assets)));
    }
    items
}

pub(super) fn property_item(property: &GraphPropertyProjection, assets: &[AssetEntry]) -> Item {
    let key = format!("property:{}:{}", property.owner_id(), property.property);
    Item {
        row: with_preview_fields(
            with_live_fields(
                row(&key, &property.label, "", "property", Some(property), "", assets),
                None,
            ),
            None,
        ),
        key,
        rect: Rect {
            x: property.x,
            y: property.y,
            width: property.width,
            height: 30.0,
        },
        selected: false,
        output: false,
        port: None,
        swatch: property.is_color.then_some(property.swatch),
        live_status: None,
        preview_failed: false,
    }
}

fn with_preview_fields(row: UICollectionRow, preview_error: Option<&str>) -> UICollectionRow {
    let has_error = preview_error.is_some();
    let text = match preview_error {
        Some(message) if !message.trim().is_empty() => message,
        Some(_) => "Preview failed",
        None => "",
    };
    row.flag("preview-has-error", has_error).text("preview-error", text)
}

fn with_live_fields(row: UICollectionRow, live: Option<&GraphNodeLiveState>) -> UICollectionRow {
    let live_progress = live.and_then(|state| state.progress);
    let live_value = live.and_then(|state| state.value.as_deref()).unwrap_or("");
    let live_diagnostic = live.and_then(|state| state.diagnostic.as_deref()).unwrap_or("");
    row.flag("live-has-progress", live_progress.is_some())
        .number("live-progress", f64::from(live_progress.unwrap_or(0.0).clamp(0.0, 1.0)))
        .flag("live-has-value", !live_value.is_empty())
        .text("live-value", live_value)
        .flag("live-has-diagnostic", !live_diagnostic.is_empty())
        .text("live-diagnostic", live_diagnostic)
}

fn row(
    key: &str,
    title: &str,
    kind: &str,
    category: &str,
    property: Option<&GraphPropertyProjection>,
    tooltip: &str,
    assets: &[AssetEntry],
) -> UICollectionRow {
    let control = property.map_or("", |property| property.control_kind);
    let count = property.map_or(0, |property| property.component_count);
    let list = control == "list";
    let row = UICollectionRow::new(key)
        .text("title", title)
        .text("kind", kind)
        .text("tooltip", tooltip)
        .flag("graph-node", category == "node")
        .flag("graph-port", category == "port")
        .flag("graph-property", category == "property")
        .flag("scalar", control == "text")
        .flag("slider", control == "slider")
        .flag("toggle", control == "bool")
        .flag("enum", control == "enum")
        .flag("vector", count >= 2)
        .flag("z-visible", count >= 3)
        .flag("w-visible", count >= 4)
        .flag("color", property.is_some_and(|property| property.is_color))
        .flag("checked", property.is_some_and(|property| property.checked))
        .text("value", property.map_or("", |property| &property.value))
        .text("x", property.map_or("", |property| &property.value_x))
        .text("y", property.map_or("", |property| &property.value_y))
        .text("z", property.map_or("", |property| &property.value_z))
        .text("w", property.map_or("", |property| &property.value_w))
        .flag("removable", property.is_some_and(|property| property.removable))
        .flag("asset", control == "asset")
        .flag(
            "has-open",
            property.is_some_and(|row| control == "asset" && !row.value.is_empty()),
        )
        .text(
            "reference",
            property
                .filter(|_| control == "asset")
                .map_or(String::new(), |property| asset_reference_label(assets, &property.value)),
        );
    let index = property.map_or(-1, |property| property.list_index);
    let elements = property.filter(|_| list).map_or("", |row| &row.value);
    acacia_editor_ui::list_field::row(row, title, list, true, &ArrayActions::new(index, false, true, elements))
}

use acacia_editor_host::graph_projection::{GraphProjection, GraphPropertyProjection, GraphRect};
use acacia_graph::PortDirection;
use acacia_ui::script::UiCollectionRow;

pub(super) struct Item {
    pub key: String,
    pub row: UiCollectionRow,
    pub rect: GraphRect,
    pub selected: bool,
    pub output: bool,
    pub port: Option<([u8; 3], bool)>,
    pub swatch: Option<[u8; 4]>,
}

pub(super) fn items(projection: &GraphProjection, zoom: f32) -> Vec<Item> {
    let mut items = Vec::new();
    for node in &projection.nodes {
        let key = format!("node:{}", node.id);
        items.push(Item {
            row: row(&key, &node.title, &node.kind, "node", None),
            key,
            rect: node.rect,
            selected: node.selected,
            output: false,
            port: None,
            swatch: None,
        });
        for port in &projection.ports[node.port_start..node.port_start + node.port_count] {
            let key = format!("port:{}", port.id);
            let output = port.direction == PortDirection::Output;
            let radius = 6.0_f32.max(5.0 / zoom);
            let width = node.rect.width * 0.5 + radius;
            let height = 22.0_f32.max(2.0 * radius);
            items.push(Item {
                row: row(&key, &port.label, "", "port", None),
                key,
                rect: GraphRect {
                    x: if output {
                        port.anchor[0] + radius - width
                    } else {
                        port.anchor[0] - radius
                    },
                    y: port.anchor[1] - height / 2.0,
                    width,
                    height,
                },
                selected: port.selected,
                output,
                port: Some((port.tint, port.connected)),
                swatch: None,
            });
        }
        for property in &projection.properties[node.prop_start..node.prop_start + node.prop_count] {
            let key = format!("property:{}:{}", property.node, property.property);
            items.push(Item {
                row: row(&key, &property.label, "", "property", Some(property)),
                key,
                rect: GraphRect {
                    x: property.x,
                    y: property.y,
                    width: property.width,
                    height: 30.0,
                },
                selected: false,
                output: false,
                port: None,
                swatch: property.is_color.then_some(property.swatch),
            });
        }
    }
    items
}

fn row(
    key: &str,
    title: &str,
    kind: &str,
    category: &str,
    property: Option<&GraphPropertyProjection>,
) -> UiCollectionRow {
    let control = property.map_or("", |property| property.control_kind);
    let count = property.map_or(0, |property| property.component_count);
    UiCollectionRow::new(key)
        .text("title", title)
        .text("kind", kind)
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
}

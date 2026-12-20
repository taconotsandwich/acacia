use acacia_core::Rect;
use std::collections::BTreeSet;

use crate::graph_projection::minimap_fit_region;
use acacia_editor::state::AssetEntry;
use acacia_ui_api::UIDocumentInstanceId;
use acacia_ui_script::{UICollectionRow, UICollectionRows, UIPresentationCommands};

use super::{Graph, geometry, regions, rows, side};
use acacia_editor_ui::{
    elements::Elements,
    presentation::{flag, number, text},
};

pub(super) struct PortStyle {
    pub border_width: f32,
    pub border_color: [u8; 4],
    pub fill_color: [u8; 4],
}

pub(super) fn item_style_fields(
    row: UICollectionRow,
    rect: Rect,
    item_class: &str,
    port: Option<PortStyle>,
    swatch: Option<[u8; 4]>,
) -> UICollectionRow {
    let port = port.unwrap_or(PortStyle {
        border_width: 0.0,
        border_color: [0, 0, 0, 0],
        fill_color: [0, 0, 0, 0],
    });
    let swatch = swatch.unwrap_or([0, 0, 0, 0]);
    geometry::row_rect(row, rect)
        .text("item-class", item_class)
        .number("port-bd-w", f64::from(port.border_width))
        .number("port-bd-r", f64::from(port.border_color[0]))
        .number("port-bd-g", f64::from(port.border_color[1]))
        .number("port-bd-b", f64::from(port.border_color[2]))
        .number("port-bd-a", f64::from(port.border_color[3]) / 255.0)
        .number("port-bg-r", f64::from(port.fill_color[0]))
        .number("port-bg-g", f64::from(port.fill_color[1]))
        .number("port-bg-b", f64::from(port.fill_color[2]))
        .number("port-bg-a", f64::from(port.fill_color[3]) / 255.0)
        .number("swatch-r", f64::from(swatch[0]))
        .number("swatch-g", f64::from(swatch[1]))
        .number("swatch-b", f64::from(swatch[2]))
        .number("swatch-a", f64::from(swatch[3]) / 255.0)
}

impl Graph {
    pub fn publish(
        &mut self,
        commands: &mut UIPresentationCommands,
        document: UIDocumentInstanceId,
        generation: u32,
        assets: &[AssetEntry],
        elements: &Elements,
        collections: &mut UICollectionRows,
    ) {
        if self.document != Some((document, generation)) {
            self.items.clear(commands);
            self.document = Some((document, generation));
        }
        self.editing.publish(commands);
        self.menus
            .publish(commands, document, elements, collections, self.bounds);
        self.live.publish(commands, document, elements, collections);
        for (element, captured) in self.input.access.drain(..) {
            if captured {
                commands.declare_access(element);
            } else {
                commands.release_access(element);
            }
        }
        if let Some(canvas) = self.input.focus_canvas.take() {
            commands.focus(canvas);
        }
        flag(
            commands,
            document,
            "graph-marquee",
            self.input.preview.marquee.is_some(),
        );
        if let Some(rect) = self.input.preview.marquee {
            geometry::rect(commands, document, "graph-marquee", rect);
        }
        let panel = self.panel.as_ref();
        for (name, value) in [
            ("graph-selected", panel.is_some()),
            ("graph-empty", panel.is_none()),
            ("graph-snap", self.view.snap_enabled),
            ("graph-map", self.view.minimap_visible),
            ("graph-map-visible", panel.is_some() && self.view.minimap_visible),
            ("graph-nested", panel.is_some_and(regions::nested)),
        ]
        .into_iter()
        .chain(side::flags(panel))
        {
            flag(commands, document, name, value);
        }
        for (name, value) in [
            (
                "graph-name",
                panel.map_or("No Graph selected", |panel| panel.name.as_str()),
            ),
            ("graph-domain", panel.map_or("", |panel| panel.domain.as_str())),
            ("graph-plane-class", panel.map_or("", side::plane_class)),
            (
                "graph-status-class",
                if panel.is_some_and(|panel| !panel.diagnostic.is_empty()) {
                    "warn"
                } else {
                    ""
                },
            ),
            (
                "graph-status",
                panel.map_or(self.error.as_str(), |panel| {
                    if panel.diagnostic.is_empty() {
                        &panel.status
                    } else {
                        &panel.diagnostic
                    }
                }),
            ),
        ] {
            text(commands, document, name, value);
        }
        text(
            commands,
            document,
            "graph-zoom",
            &format!("{}%", (panel.map_or(1.0, |panel| panel.zoom) * 100.0).round()),
        );

        let Some(panel) = panel else {
            for name in [
                "graph-grid",
                "graph-backdrops",
                "graph-wires",
                "graph-guides",
                "graph-items",
                "graph-minimap-nodes",
                "graph-crumbs",
            ]
            .into_iter()
            .chain(side::COLLECTIONS)
            {
                collections.publish(commands, document, name, Vec::new());
            }
            self.items.retain(commands, |_, _| false);
            return;
        };
        collections.publish(commands, document, "graph-crumbs", regions::crumbs(panel));
        let mut projection = panel.projection.clone();
        self.editing.preserve(&mut projection.properties);
        let projection = &projection;
        for (name, rows) in side::rows(&self.editing, &self.sliders, panel, projection, assets) {
            collections.publish(commands, document, name, rows);
        }
        collections.publish(
            commands,
            document,
            "graph-plane-points",
            self.plane.points(panel.point_plane.as_ref(), assets),
        );
        let pan = self.input.preview.pan.unwrap_or(panel.pan);
        let zoom = panel.zoom;
        let inv_zoom = if zoom > 0.0 { 1.0 / zoom } else { 1.0 };
        number(
            commands,
            document,
            "graph-surface-w",
            f64::from(projection.surface_size[0]),
        );
        number(
            commands,
            document,
            "graph-surface-h",
            f64::from(projection.surface_size[1]),
        );
        number(commands, document, "graph-surface-pan-x", f64::from(pan[0]));
        number(commands, document, "graph-surface-pan-y", f64::from(pan[1]));
        number(commands, document, "graph-surface-zoom", f64::from(zoom));
        number(commands, document, "graph-surface-inv-zoom", f64::from(inv_zoom));

        let grid = geometry::grid_paths(pan, zoom, [self.bounds[2], self.bounds[3]]);
        collections.publish(
            commands,
            document,
            "graph-grid",
            grid.iter()
                .map(|path| {
                    geometry::row_color(
                        UICollectionRow::new(path.key)
                            .text("class", "")
                            .text("path", &path.path)
                            .number("stroke", 2.0)
                            .number("live-progress", 0.0),
                        path.color,
                    )
                })
                .collect(),
        );

        let backdrops = projection
            .groups
            .iter()
            .map(|group| {
                (
                    format!("group:{}", group.id),
                    group.title.as_str(),
                    "",
                    group.rect,
                    group.selected,
                    "group",
                )
            })
            .chain(projection.notes.iter().map(|note| {
                (
                    format!("note:{}", note.id),
                    note.title.as_str(),
                    note.text.as_str(),
                    note.rect,
                    note.selected,
                    "note",
                )
            }))
            .map(|(key, title, description, rect, selected, kind)| {
                let class = if selected {
                    format!("{kind} selected")
                } else {
                    kind.into()
                };
                geometry::row_rect(
                    UICollectionRow::new(key)
                        .text("title", title)
                        .text("description", description)
                        .text("class", class),
                    rect,
                )
            })
            .collect();
        collections.publish(commands, document, "graph-backdrops", backdrops);

        let live_active = self.live.is_active();
        let live_stale = self.live.is_stale();
        let mut wires = projection
            .wires
            .iter()
            .map(|wire| {
                // Slint strokes wires in screen pixels over the zoomed
                // surface.
                let [r, g, b] = wire.tint;
                let edge_active = live_active && wire.live.as_ref().is_some_and(|live| live.active);
                let edge_progress = wire
                    .live
                    .as_ref()
                    .and_then(|live| live.progress)
                    .map(|progress| progress.clamp(0.0, 1.0))
                    .unwrap_or(if edge_active { 1.0 } else { 0.0 });
                let wire_class = if edge_active && live_stale {
                    "live-active live-stale"
                } else if edge_active {
                    "live-active"
                } else if live_stale {
                    "live-stale"
                } else {
                    ""
                };
                let color = if edge_active {
                    let alpha = if live_stale { 115 } else { 255 };
                    [138, 224, 184, alpha]
                } else if wire.selected {
                    [255, 255, 255, 255]
                } else {
                    [r, g, b, 255]
                };
                let stroke = if edge_active {
                    2.75
                } else if wire.selected {
                    2.5
                } else {
                    1.75
                };
                geometry::row_color(
                    UICollectionRow::new(wire.id.to_string())
                        .text("class", wire_class)
                        .text("path", &wire.path)
                        .number("stroke", stroke / f64::from(zoom))
                        .number("live-progress", f64::from(edge_progress)),
                    color,
                )
            })
            .collect::<Vec<_>>();
        if let Some(wire) = &self.input.preview.wire {
            let (start, end) = if wire.output {
                (wire.origin, wire.cursor)
            } else {
                (wire.cursor, wire.origin)
            };
            wires.push(geometry::row_color(
                UICollectionRow::new("preview")
                    .text("class", "")
                    .text("path", crate::graph_projection::graph_wire_segment(start, end))
                    .number("stroke", 2.0 / f64::from(zoom))
                    .number("live-progress", 0.0),
                brighter(wire.tint),
            ));
        }
        collections.publish(commands, document, "graph-wires", wires);

        let guides = self
            .input
            .preview
            .guides
            .iter()
            .enumerate()
            .map(|(index, guide)| {
                // Slint fills a 1 px rectangle from the guide's position, so the
                // stroke is centred half a screen pixel past it.
                let position = guide.position + 0.5 / zoom;
                let (start, end) = if guide.orientation == "vertical" {
                    ([position, guide.span_from], [position, guide.span_to])
                } else {
                    ([guide.span_from, position], [guide.span_to, position])
                };
                geometry::row_color(
                    UICollectionRow::new(index.to_string())
                        .text("class", "")
                        .text("path", format!("M {} {} L {} {}", start[0], start[1], end[0], end[1]))
                        .number("stroke", 1.0 / f64::from(zoom))
                        .number("live-progress", 0.0),
                    [255, 255, 255, 102],
                )
            })
            .collect();
        collections.publish(commands, document, "graph-guides", guides);

        let mut keep = BTreeSet::new();
        let mut slider_keys = Vec::new();
        let mut records = Vec::new();
        for item in rows::items(projection, zoom, assets) {
            let property = projection.properties.iter().find(|property| {
                item.key == format!("property:{}:{}", property.owner_id(), property.property)
                    && property.control_kind == "slider"
            });
            if property.is_some() {
                slider_keys.push(item.key.clone());
            }
            let dragged = self
                .input
                .preview
                .node
                .as_ref()
                .is_some_and(|(id, _)| item.key == format!("node:{id}"));
            let selected = item.selected || item.key.strip_prefix("port:") == Some(self.view.pending_port.as_str());
            let dim = item.port.is_some()
                && self.input.preview.wire.as_ref().is_some_and(|wire| {
                    item.key != format!("port:{}", wire.source)
                        && !self
                            .compatible_ports
                            .iter()
                            .any(|port| item.key == format!("port:{port}"))
                });
            let mut classes = Vec::new();
            if dim {
                classes.push("dim");
            }
            if selected {
                classes.push("selected");
            }
            if dragged {
                classes.push("dragged");
            }
            if item.output {
                classes.push("output");
            }
            if live_active && item.key.starts_with("node:") {
                let status_class = match item.live_status {
                    Some(crate::live::GraphLiveStatus::Active) => "live-active",
                    Some(crate::live::GraphLiveStatus::Succeeded) => "live-succeeded",
                    Some(crate::live::GraphLiveStatus::Failed) => "live-failed",
                    Some(crate::live::GraphLiveStatus::Inactive) | None => "live-inactive",
                };
                classes.push(status_class);
                if live_stale {
                    classes.push("live-stale");
                }
            }
            let item_class = classes.join(" ");

            let port_style = item.port.map(|([r, g, b], connected)| {
                let id = item.key.strip_prefix("port:").unwrap();
                let source = self.input.preview.wire.as_ref().is_some_and(|wire| wire.source == id);
                let compatible = self.compatible_ports.iter().any(|port| port == id);
                let hovered = self.input.hovered_port.as_deref() == Some(id);
                let rejected = self.input.rejected_port.as_ref().is_some_and(|(port, _)| port == id);
                let armed = self.view.pending_port == id || source;
                let lit = item.selected || armed || compatible || hovered;
                let border_width = if rejected {
                    3.0
                } else if hovered || compatible {
                    2.0
                } else {
                    1.5
                } / zoom;
                let border_color = if rejected {
                    [255, 107, 107, 255]
                } else if lit {
                    [255, 255, 255, 255]
                } else {
                    [r, g, b, 255]
                };
                let fill_color = if armed {
                    [255, 255, 255, 255]
                } else if connected {
                    [r, g, b, 255]
                } else {
                    [12, 12, 12, 255]
                };
                PortStyle {
                    border_width,
                    border_color,
                    fill_color,
                }
            });

            let row = item_style_fields(item.row, item.rect, &item_class, port_style, item.swatch);
            records.push(self.sliders.row(&item.key, property, row));
        }
        collections.publish(commands, document, "graph-items", records);
        if let Some(view) = elements.get("graph-items") {
            for key in &slider_keys {
                for local in super::sliders::ELEMENTS {
                    let slot = format!("graph-items/{key}/{local}");
                    keep.insert(slot.clone());
                    // Value changes must not release handles that an in-progress
                    // slider gesture still owns.
                    self.items.request(commands, view, slot, key, local, false);
                }
            }
        }
        for key in &slider_keys {
            self.sliders.paint(key, commands, &self.items);
        }

        let viewport = Rect {
            x: -pan[0] / zoom,
            y: -pan[1] / zoom,
            width: self.bounds[2] / zoom,
            height: self.bounds[3] / zoom,
        };
        let minimap_size = if self.minimap_size[0] > 0.0 && self.minimap_size[1] > 0.0 {
            self.minimap_size
        } else {
            [96.0, 64.0]
        };
        // Blips sit inside the frame's 1 px border.
        let mut transform = geometry::minimap_fit(minimap_fit_region(panel.content, viewport), minimap_size);
        transform.offset = transform.offset.map(|offset| offset - 1.0);
        let minimap_nodes = projection
            .nodes
            .iter()
            .map(|node| {
                let mut rect = geometry::minimap_rect(transform, node.rect);
                rect.width = rect.width.max(2.0);
                rect.height = rect.height.max(2.0);
                geometry::row_rect(
                    UICollectionRow::new(node.id.to_string())
                        .text("class", if node.selected { "selected" } else { "" }),
                    rect,
                )
            })
            .collect();
        collections.publish(commands, document, "graph-minimap-nodes", minimap_nodes);
        geometry::rect(
            commands,
            document,
            "graph-minimap-viewport",
            geometry::minimap_rect(transform, viewport),
        );
        self.items.retain(commands, |slot, _| keep.contains(slot));
    }
}

/// Slint's `Color::brighter`: the HSV value grows by `1.4`, which scales
/// every channel alike and saturates each one at white.
fn brighter([r, g, b]: [u8; 3]) -> [u8; 4] {
    let channel = |value: u8| (value as f32 * 1.4).round().min(255.0) as u8;
    [channel(r), channel(g), channel(b), 255]
}

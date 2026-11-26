use std::collections::BTreeSet;

use acacia_editor::state::AssetEntry;
use acacia_editor_host::graph_projection::{GraphRect, minimap_fit_region};
use acacia_ui::script::{UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::UiDocumentInstanceId;

use super::{Graph, geometry, regions, rows, side};
use acacia_editor_ui::{
    elements::Elements,
    presentation::{flag, text},
};

const BORDER_WIDTHS: [&str; 4] = [
    "border-top-width",
    "border-right-width",
    "border-bottom-width",
    "border-left-width",
];
const BORDER_RADII: [&str; 4] = [
    "border-top-left-radius",
    "border-top-right-radius",
    "border-bottom-right-radius",
    "border-bottom-left-radius",
];

struct Paint {
    key: String,
    local: &'static str,
    rect: Option<GraphRect>,
    colors: Vec<(&'static str, [u8; 4])>,
    selected: bool,
    /// The node a drag moves, which `node.slint` strokes as if selected.
    dragged: bool,
    output: bool,
    lengths: Vec<(&'static str, f32)>,
    dim: bool,
    /// Lays the box out in screen pixels and scales it back into the
    /// surface, for content that does not zoom with the canvas.
    screen: Option<f32>,
}

impl Paint {
    fn new(key: impl Into<String>, local: &'static str) -> Self {
        Self {
            key: key.into(),
            local,
            rect: None,
            colors: Vec::new(),
            selected: false,
            dragged: false,
            output: false,
            lengths: Vec::new(),
            dim: false,
            screen: None,
        }
    }
}

impl Graph {
    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        generation: u32,
        assets: &[AssetEntry],
        elements: &Elements,
        collections: &mut UiCollectionRows,
    ) {
        if self.document != Some((document, generation)) {
            self.items.clear(commands);
            self.document = Some((document, generation));
        }
        self.editing.publish(commands);
        self.menus
            .publish(commands, document, elements, collections, self.bounds);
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
        if let (Some(element), Some(rect)) =
            (elements.get("graph-marquee"), self.input.preview.marquee)
        {
            geometry::rect(commands, element, rect);
        }
        let panel = self.panel.as_ref();
        for (name, value) in [
            ("graph-selected", panel.is_some()),
            ("graph-empty", panel.is_none()),
            ("graph-snap", self.view.snap_enabled),
            ("graph-map", self.view.minimap_visible),
            (
                "graph-map-visible",
                panel.is_some() && self.view.minimap_visible,
            ),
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
            (
                "graph-domain",
                panel.map_or("", |panel| panel.domain.as_str()),
            ),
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
            &format!(
                "{}%",
                (panel.map_or(1.0, |panel| panel.zoom) * 100.0).round()
            ),
        );

        let mut keep = BTreeSet::new();
        let mut frame = Frame {
            graph: &mut self.items,
            commands,
            document,
            elements,
            collections,
            keep: &mut keep,
        };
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
                frame.publish(name, Vec::new(), Vec::new());
            }
            self.items.retain(commands, |_, _, _| false);
            return;
        };
        frame.publish("graph-crumbs", regions::crumbs(panel), Vec::new());
        let mut projection = panel.projection.clone();
        self.editing.preserve(&mut projection.properties);
        let projection = &projection;
        for (name, rows) in side::rows(&self.editing, &self.sliders, panel, projection, assets) {
            frame.publish(name, rows, Vec::new());
        }
        let (points, rects) = self.plane.points(panel.point_plane.as_ref(), assets);
        frame.publish(
            "graph-plane-points",
            points,
            rects
                .into_iter()
                .map(|(key, rect)| {
                    let mut paint = Paint::new(key, "graph-plane-point");
                    paint.rect = Some(rect);
                    paint
                })
                .collect(),
        );
        let pan = self.input.preview.pan.unwrap_or(panel.pan);
        if let Some(surface) = elements.get("graph-surface") {
            geometry::length(
                frame.commands,
                surface,
                "width",
                projection.surface_size[0] as f32,
            );
            geometry::length(
                frame.commands,
                surface,
                "height",
                projection.surface_size[1] as f32,
            );
            geometry::transform(frame.commands, surface, pan, panel.zoom);
        }

        let grid = geometry::grid_paths(pan, panel.zoom, [self.bounds[2], self.bounds[3]]);
        frame.publish(
            "graph-grid",
            grid.iter()
                .map(|path| {
                    UiCollectionRow::new(path.key)
                        .text("path", &path.path)
                        .number("stroke", 2.0)
                })
                .collect(),
            grid.iter()
                .map(|path| {
                    let mut paint = Paint::new(path.key, "graph-wire");
                    paint.colors.push(("color", path.color));
                    paint
                })
                .collect(),
        );

        let mut backdrops = Vec::new();
        let mut paints = Vec::new();
        for (key, title, description, rect, selected, class) in projection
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
        {
            backdrops.push(
                UiCollectionRow::new(&key)
                    .text("title", title)
                    .text("description", description)
                    .text("class", class),
            );
            let mut paint = Paint::new(key, "graph-backdrop");
            paint.rect = Some(rect);
            paint.selected = selected;
            paints.push(paint);
        }
        frame.publish("graph-backdrops", backdrops, paints);
        let mut wires = projection
            .wires
            .iter()
            .map(|wire| {
                // Slint strokes wires in screen pixels over the zoomed
                // surface.
                UiCollectionRow::new(wire.id.to_string())
                    .text("path", &wire.path)
                    .number(
                        "stroke",
                        (if wire.selected { 2.5 } else { 1.75 }) / panel.zoom as f64,
                    )
            })
            .collect::<Vec<_>>();
        let mut wire_paints = projection
            .wires
            .iter()
            .map(|wire| {
                let mut paint = Paint::new(wire.id.to_string(), "graph-wire");
                let [r, g, b] = wire.tint;
                paint.colors.push((
                    "color",
                    if wire.selected {
                        [255, 255, 255, 255]
                    } else {
                        [r, g, b, 255]
                    },
                ));
                paint
            })
            .collect::<Vec<_>>();
        if let Some(wire) = &self.input.preview.wire {
            let (start, end) = if wire.output {
                (wire.origin, wire.cursor)
            } else {
                (wire.cursor, wire.origin)
            };
            wires.push(
                UiCollectionRow::new("preview")
                    .text(
                        "path",
                        acacia_editor_host::graph_projection::graph_wire_segment(start, end),
                    )
                    .number("stroke", 2.0 / panel.zoom as f64),
            );
            let mut paint = Paint::new("preview", "graph-wire");
            paint.colors.push(("color", brighter(wire.tint)));
            wire_paints.push(paint);
        }
        frame.publish("graph-wires", wires, wire_paints);
        let mut guides = Vec::new();
        let mut guide_paints = Vec::new();
        for (index, guide) in self.input.preview.guides.iter().enumerate() {
            // Slint fills a 1 px rectangle from the guide's position, so the
            // stroke is centred half a screen pixel past it.
            let position = guide.position + 0.5 / panel.zoom;
            let (start, end) = if guide.orientation == "vertical" {
                ([position, guide.span_from], [position, guide.span_to])
            } else {
                ([guide.span_from, position], [guide.span_to, position])
            };
            guides.push(
                UiCollectionRow::new(index.to_string())
                    .text(
                        "path",
                        format!("M {} {} L {} {}", start[0], start[1], end[0], end[1]),
                    )
                    .number("stroke", 1.0 / panel.zoom as f64),
            );
            let mut paint = Paint::new(index.to_string(), "graph-wire");
            paint.colors.push(("color", [255, 255, 255, 102]));
            guide_paints.push(paint);
        }
        frame.publish("graph-guides", guides, guide_paints);

        let mut records = Vec::new();
        let mut paints = Vec::new();
        for item in rows::items(projection, panel.zoom, assets) {
            let property = projection.properties.iter().find(|property| {
                item.key == format!("property:{}:{}", property.owner_id(), property.property)
                    && property.control_kind == "slider"
            });
            records.push(self.sliders.row(&item.key, property, item.row));
            if property.is_some() {
                for local in super::sliders::ELEMENTS {
                    let mut paint = Paint::new(&item.key, local);
                    // `FlatSlider` zooms only its box: the knob, the groove
                    // and the groove's inset stay screen pixels.
                    if local == "graph-property-slider-host" {
                        paint.screen = Some(panel.zoom);
                        paint.lengths.push(("height", 22.0 * panel.zoom));
                    }
                    paints.push(paint);
                }
            }
            let dragged = self
                .input
                .preview
                .node
                .as_ref()
                .is_some_and(|(id, _)| item.key == format!("node:{id}"));
            let mut paint = Paint::new(&item.key, "graph-item");
            paint.rect = Some(item.rect);
            paint.selected = item.selected
                || item.key.strip_prefix("port:") == Some(self.view.pending_port.as_str());
            paint.dragged = dragged;
            paint.output = item.output;
            paint.dim = item.port.is_some()
                && self.input.preview.wire.as_ref().is_some_and(|wire| {
                    item.key != format!("port:{}", wire.source)
                        && !self
                            .compatible_ports
                            .iter()
                            .any(|port| item.key == format!("port:{port}"))
                });
            paints.push(paint);
            // `node.slint` strokes the node's edge, its header rule and its
            // property rules in screen pixels over the zoomed body.
            let hairline = 1.0 / panel.zoom;
            if item.key.starts_with("node:") || item.key.starts_with("edge:") {
                let edge = if item.selected || dragged { 2.0 } else { 1.0 } * hairline;
                let mut body = Paint::new(&item.key, "graph-node");
                body.lengths.extend(BORDER_WIDTHS.map(|name| (name, edge)));
                body.lengths
                    .extend(BORDER_RADII.map(|name| (name, 2.0 * hairline)));
                paints.push(body);
                // The header sits over the edge, and its top inset balances
                // the rule so the title stays centred.
                let mut header = Paint::new(&item.key, "graph-node-header");
                header.lengths.extend([
                    ("left", -edge),
                    ("right", -edge),
                    ("top", -edge),
                    ("padding-top", hairline),
                    ("border-bottom-width", hairline),
                ]);
                paints.push(header);
            } else if item.key.starts_with("property:") {
                let mut rule = Paint::new(&item.key, "graph-property");
                rule.lengths.push(("border-bottom-width", hairline));
                paints.push(rule);
            }
            if let Some(([r, g, b], connected)) = item.port {
                let mut paint = Paint::new(&item.key, "graph-port-dot");
                let id = item.key.strip_prefix("port:").unwrap();
                let source = self
                    .input
                    .preview
                    .wire
                    .as_ref()
                    .is_some_and(|wire| wire.source == id);
                let compatible = self.compatible_ports.iter().any(|port| port == id);
                let hovered = self.input.hovered_port.as_deref() == Some(id);
                let rejected = self
                    .input
                    .rejected_port
                    .as_ref()
                    .is_some_and(|(port, _)| port == id);
                let armed = self.view.pending_port == id || source;
                let selected = item.selected || armed || compatible || hovered;
                let border = if rejected {
                    3.0
                } else if hovered || compatible {
                    2.0
                } else {
                    1.5
                } / panel.zoom;
                paint
                    .lengths
                    .extend(BORDER_WIDTHS.map(|edge| (edge, border)));
                paint.colors.push((
                    "border-top-color",
                    if rejected {
                        [255, 107, 107, 255]
                    } else if selected {
                        [255, 255, 255, 255]
                    } else {
                        [r, g, b, 255]
                    },
                ));
                for edge in [
                    "border-right-color",
                    "border-bottom-color",
                    "border-left-color",
                ] {
                    paint.colors.push((edge, paint.colors[0].1));
                }
                paint.colors.push((
                    "background-color",
                    if armed {
                        [255, 255, 255, 255]
                    } else if connected {
                        [r, g, b, 255]
                    } else {
                        [12, 12, 12, 255]
                    },
                ));
                paints.push(paint);
                // `node.slint` lays the label out in screen pixels beside
                // the zoomed port cell, so the surface scale is undone here.
                let mut label = Paint::new(&item.key, "graph-port-label");
                label.rect = Some(GraphRect {
                    x: if item.output { -102.0 } else { 14.0 } / panel.zoom,
                    y: -4.0 / panel.zoom,
                    width: 98.0 / panel.zoom,
                    height: 18.0 / panel.zoom,
                });
                label.lengths.push(("font-size", 10.0 / panel.zoom));
                label.lengths.push(("line-height", 18.0 / panel.zoom));
                paints.push(label);
            }
            if let Some(swatch) = item.swatch {
                let mut paint = Paint::new(&item.key, "graph-property-swatch");
                paint.colors.push(("background-color", swatch));
                paints.push(paint);
            }
        }
        frame.publish("graph-items", records, paints);
        for property in projection
            .properties
            .iter()
            .filter(|property| property.control_kind == "slider")
        {
            self.sliders.paint(
                &format!("property:{}:{}", property.owner_id(), property.property),
                property,
                frame.commands,
                frame.graph,
            );
        }

        let viewport = GraphRect {
            x: -pan[0] / panel.zoom,
            y: -pan[1] / panel.zoom,
            width: self.bounds[2] / panel.zoom,
            height: self.bounds[3] / panel.zoom,
        };
        // Blips sit inside the frame's 1 px border.
        let mut transform =
            geometry::minimap_fit(minimap_fit_region(panel.content, viewport), [160.0, 108.0]);
        transform.offset = transform.offset.map(|offset| offset - 1.0);
        frame.publish(
            "graph-minimap-nodes",
            projection
                .nodes
                .iter()
                .map(|node| {
                    UiCollectionRow::new(node.id.to_string())
                        .text("class", if node.selected { "selected" } else { "" })
                })
                .collect(),
            projection
                .nodes
                .iter()
                .map(|node| {
                    let mut paint = Paint::new(node.id.to_string(), "graph-minimap-node");
                    let mut rect = geometry::minimap_rect(transform, node.rect);
                    rect.width = rect.width.max(2.0);
                    rect.height = rect.height.max(2.0);
                    paint.rect = Some(rect);
                    paint.selected = node.selected;
                    paint
                })
                .collect(),
        );
        if let Some(element) = elements.get("graph-minimap-viewport") {
            geometry::rect(
                frame.commands,
                element,
                geometry::minimap_rect(transform, viewport),
            );
        }
        self.items
            .retain(commands, |slot, _, _| keep.contains(slot));
    }
}

struct Frame<'a> {
    graph: &'a mut acacia_editor_ui::collection_elements::CollectionElements,
    commands: &'a mut UiPresentationCommands,
    document: UiDocumentInstanceId,
    elements: &'a Elements,
    collections: &'a mut UiCollectionRows,
    keep: &'a mut BTreeSet<String>,
}

impl Frame<'_> {
    fn publish(&mut self, name: &'static str, rows: Vec<UiCollectionRow>, paints: Vec<Paint>) {
        self.collections
            .publish(self.commands, self.document, name, rows);
        let Some(view) = self.elements.get(name) else {
            return;
        };
        for paint in paints {
            let slot = format!("{name}/{}/{}", paint.key, paint.local);
            self.keep.insert(slot.clone());
            // These keyed views keep every row mounted. Value changes must not
            // release handles that an in-progress control gesture still owns.
            self.graph.request(
                self.commands,
                view,
                slot.clone(),
                &paint.key,
                paint.local,
                false,
            );
            let Some(element) = self.graph.get(&slot) else {
                continue;
            };
            if let Some(rect) = paint.rect {
                geometry::rect(self.commands, element, rect);
            }
            for (name, color) in paint.colors {
                geometry::color(self.commands, element, name, color);
            }
            for (name, value) in paint.lengths {
                geometry::length(self.commands, element, name, value);
            }
            if let Some(zoom) = paint.screen {
                geometry::percent(self.commands, element, "width", zoom * 100.0);
                geometry::transform(self.commands, element, [0.0, 0.0], 1.0 / zoom);
            }
            self.commands.set_class(element, "dim", paint.dim);
            self.commands.set_class(element, "selected", paint.selected);
            self.commands.set_class(element, "dragged", paint.dragged);
            self.commands.set_class(element, "output", paint.output);
        }
    }
}

/// Slint's `Color::brighter`: the HSV value grows by `1.4`, which scales
/// every channel alike and saturates each one at white.
fn brighter([r, g, b]: [u8; 3]) -> [u8; 4] {
    let channel = |value: u8| (value as f32 * 1.4).round().min(255.0) as u8;
    [channel(r), channel(g), channel(b), 255]
}

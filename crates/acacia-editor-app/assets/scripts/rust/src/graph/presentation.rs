use std::collections::BTreeSet;

use acacia_editor_host::graph_projection::{minimap_fit_region, minimap_transform, GraphRect};
use acacia_ui::script::{UiCollectionRow, UiCollectionRows, UiPresentationCommands};
use acacia_ui_api::UiDocumentInstanceId;

use super::{geometry, rows, Graph};
use crate::{
    elements::Elements,
    presentation::{flag, text},
};

struct Paint {
    key: String,
    local: &'static str,
    rect: Option<GraphRect>,
    colors: Vec<(&'static str, [u8; 4])>,
    selected: bool,
    output: bool,
    lengths: Vec<(&'static str, f32)>,
    dim: bool,
}

impl Paint {
    fn new(key: impl Into<String>, local: &'static str) -> Self {
        Self {
            key: key.into(),
            local,
            rect: None,
            colors: Vec::new(),
            selected: false,
            output: false,
            lengths: Vec::new(),
            dim: false,
        }
    }
}

impl Graph {
    pub fn publish(
        &mut self,
        commands: &mut UiPresentationCommands,
        document: UiDocumentInstanceId,
        generation: u32,
        elements: &Elements,
        collections: &mut UiCollectionRows,
    ) {
        if self.document != Some((document, generation)) {
            self.items.clear(commands);
            self.document = Some((document, generation));
        }
        self.editing.publish(commands);
        self.menus
            .publish(commands, document, elements, collections, self.clipboard);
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
        ] {
            flag(commands, document, name, value);
        }
        for (name, value) in [
            (
                "graph-name",
                panel.map_or("Graph", |panel| panel.name.as_str()),
            ),
            (
                "graph-domain",
                panel.map_or("Graph", |panel| panel.domain.as_str()),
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
            ] {
                frame.publish(name, Vec::new(), Vec::new());
            }
            self.items.retain(commands, |_, _, _| false);
            return;
        };
        let mut projection = panel.projection.clone();
        self.editing.preserve(&mut projection);
        let projection = &projection;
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
                UiCollectionRow::new(wire.id.to_string())
                    .text("path", &wire.path)
                    .number("stroke", if wire.selected { 3.0 } else { 2.0 })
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
                        [238, 238, 238, 255]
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
                        &acacia_editor_host::graph_projection::graph_wire_segment(start, end),
                    )
                    .number("stroke", 2.0),
            );
            let mut paint = Paint::new("preview", "graph-wire");
            let [r, g, b] = wire.tint;
            paint.colors.push(("color", [r, g, b, 255]));
            wire_paints.push(paint);
        }
        frame.publish("graph-wires", wires, wire_paints);
        let mut guides = Vec::new();
        let mut guide_paints = Vec::new();
        for (index, guide) in self.input.preview.guides.iter().enumerate() {
            let (start, end) = if guide.orientation == "vertical" {
                (
                    [guide.position, guide.span_from],
                    [guide.position, guide.span_to],
                )
            } else {
                (
                    [guide.span_from, guide.position],
                    [guide.span_to, guide.position],
                )
            };
            guides.push(
                UiCollectionRow::new(index.to_string())
                    .text(
                        "path",
                        &format!("M {} {} L {} {}", start[0], start[1], end[0], end[1]),
                    )
                    .number("stroke", 1.0 / panel.zoom as f64),
            );
            let mut paint = Paint::new(index.to_string(), "graph-wire");
            paint.colors.push(("color", [238, 238, 238, 160]));
            guide_paints.push(paint);
        }
        frame.publish("graph-guides", guides, guide_paints);

        let mut records = Vec::new();
        let mut paints = Vec::new();
        for item in rows::items(projection, panel.zoom) {
            let property = projection.properties.iter().find(|property| {
                item.key == format!("property:{}:{}", property.node, property.property)
                    && property.control_kind == "slider"
            });
            records.push(self.sliders.row(&item.key, property, item.row));
            if property.is_some() {
                for local in super::sliders::ELEMENTS {
                    paints.push(Paint::new(&item.key, local));
                }
            }
            let mut paint = Paint::new(&item.key, "graph-item");
            paint.rect = Some(item.rect);
            paint.selected = item.selected
                || item.key.strip_prefix("port:") == Some(self.view.pending_port.as_str());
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
                let size = 12.0_f32.max(10.0 / panel.zoom);
                paint.lengths.extend([("width", size), ("height", size)]);
                let border = if rejected {
                    3.0
                } else if hovered || compatible {
                    2.0
                } else {
                    1.5
                } / panel.zoom;
                for edge in [
                    "border-top-width",
                    "border-right-width",
                    "border-bottom-width",
                    "border-left-width",
                ] {
                    paint.lengths.push((edge, border));
                }
                paint.colors.push((
                    "border-top-color",
                    if rejected {
                        [255, 107, 107, 255]
                    } else if selected {
                        [238, 238, 238, 255]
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
                        [238, 238, 238, 255]
                    } else if connected {
                        [r, g, b, 255]
                    } else {
                        [12, 12, 12, 255]
                    },
                ));
                paints.push(paint);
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
                &format!("property:{}:{}", property.node, property.property),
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
        let transform =
            minimap_transform(minimap_fit_region(panel.content, viewport), [158.0, 106.0]);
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
                    paint.rect = Some(geometry::minimap_rect(transform, node.rect));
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
    graph: &'a mut crate::collection_elements::CollectionElements,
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
            self.commands.set_class(element, "dim", paint.dim);
            self.commands.set_class(element, "selected", paint.selected);
            self.commands.set_class(element, "output", paint.output);
        }
    }
}

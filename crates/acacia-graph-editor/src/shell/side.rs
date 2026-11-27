//! The panel beside the canvas: what belongs to the graph rather than to one of
//! its elements, and the plane a selected node places its list elements on. A press
//! on the plane adds an element there; a dragged point commits where it lands, as
//! one edit, and Escape or a document that moved on drops the drag.

use crate::session::GraphEditing;
use crate::snapshot::GraphSnapshot;
use crate::{
    graph_projection::{
        GraphPlanePoint, GraphPointPlane, GraphProjection, GraphPropertyProjection, GraphRect,
    },
    graph_surface::GraphPanel,
};
use acacia_editor::{presentation::inspector::asset_reference_label, state::AssetEntry};
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui::script::{UiActionEvent, UiCollectionRow, UiPresentationSnapshot};
use acacia_ui_api::{UiActionPayloadData, UiElementId, UiEventId, UiEventPhase, UiPointerButton};
use acacia_window::{WindowId, WindowInputFrames};

use super::{
    Graph,
    editing::{Editing, Target, commit_edit},
    rows::property_item,
    sliders::Sliders,
};
use acacia_editor_ui::elements::Elements;

const POINT_RADIUS: f32 = 6.0;

/// The collections the panel publishes, which leave no rows without a graph.
pub(super) const COLLECTIONS: [&str; 5] = [
    "graph-settings",
    "graph-variable-types",
    "graph-variables",
    "graph-plane-ranges",
    "graph-plane-points",
];

/// Which of the panel's sections `panel`'s graph has anything to show in. A graph
/// with none leaves the canvas the whole width.
pub(super) fn flags(panel: Option<&GraphPanel>) -> [(&'static str, bool); 4] {
    let settings = panel.is_some_and(|panel| !panel.projection.settings.is_empty());
    let variables = panel.is_some_and(|panel| !panel.variable_types.is_empty());
    let plane = panel.is_some_and(|panel| panel.point_plane.is_some());
    [
        ("graph-side", settings || variables || plane),
        ("graph-side-settings", settings),
        ("graph-side-variables", variables),
        ("graph-side-plane", plane),
    ]
}

pub(super) fn plane_class(panel: &GraphPanel) -> &'static str {
    match &panel.point_plane {
        Some(plane) if !plane.two_axes => "line",
        _ => "",
    }
}

/// The rows of the panel's collections, but for the plane's points.
pub(super) fn rows(
    editing: &Editing,
    sliders: &Sliders,
    panel: &GraphPanel,
    projection: &GraphProjection,
    assets: &[AssetEntry],
) -> [(&'static str, Vec<UiCollectionRow>); 4] {
    let mut ranges = panel
        .point_plane
        .as_ref()
        .map_or_else(Vec::new, |plane| plane.range_rows.clone());
    editing.preserve(&mut ranges);
    let fields = |fields: &[GraphPropertyProjection]| {
        fields
            .iter()
            .map(|field| {
                let item = property_item(field, assets);
                sliders.row(&item.key, None, item.row)
            })
            .collect()
    };
    [
        (
            "graph-settings",
            fields(&projection.properties[projection.settings.clone()]),
        ),
        (
            "graph-variable-types",
            panel
                .variable_types
                .iter()
                .map(|declared| {
                    UiCollectionRow::new(&declared.data_type).text("label", &declared.label)
                })
                .collect(),
        ),
        (
            "graph-variables",
            fields(&projection.properties[projection.variables.clone()]),
        ),
        ("graph-plane-ranges", fields(&ranges)),
    ]
}

#[derive(Clone)]
struct Drag {
    source: UiElementId,
    window: u64,
    index: usize,
    target: Target,
}

#[derive(Clone, Default)]
pub(super) struct Plane {
    bounds: [f32; 4],
    drag: Option<Drag>,
    /// Where the drag holds its point, each axis `0..=1` with y upward.
    preview: Option<[f32; 2]>,
}

impl Plane {
    pub fn cancel(&mut self, access: &mut Vec<(UiElementId, bool)>) -> bool {
        self.preview = None;
        let Some(drag) = self.drag.take() else {
            return false;
        };
        access.push((drag.source, false));
        true
    }

    pub fn observe(
        &mut self,
        snapshot: &UiPresentationSnapshot,
        frames: &WindowInputFrames,
        elements: &Elements,
        session: &SessionHandle,
        access: &mut Vec<(UiElementId, bool)>,
    ) -> bool {
        let bounds = elements
            .get("graph-point-plane")
            .and_then(|element| snapshot.element(element))
            .filter(|element| element.visible.get())
            .and_then(|element| element.rect.get())
            .map(|rect| [rect.x, rect.y, rect.width.get(), rect.height.get()])
            .unwrap_or_default();
        let resized = self.bounds != bounds;
        self.bounds = bounds;
        let cancelled = self.drag.as_ref().is_some_and(|drag| {
            let state = session.read();
            bounds[2] <= 0.0
                || !state
                    .snapshot
                    .graph_panel()
                    .graph_editor
                    .as_ref()
                    .is_some_and(|graph| drag.target.current(graph))
                || frames.get(WindowId(drag.window)).is_some_and(|frame| {
                    frame
                        .key_transitions()
                        .iter()
                        .any(|key| key.pressed && key.control_path == "Keyboard/Escape")
                })
        });
        if cancelled {
            self.cancel(access);
        }
        resized || cancelled
    }

    /// Where in the plane a window position stands, kept inside it.
    fn place(&self, [x, y]: [f32; 2], two_axes: bool) -> [f32; 2] {
        let [left, top, width, height] = self.bounds;
        [
            ((x - left) / width.max(1.0)).clamp(0.0, 1.0),
            if two_axes {
                (1.0 - (y - top) / height.max(1.0)).clamp(0.0, 1.0)
            } else {
                0.5
            },
        ]
    }

    /// The rows of `plane`'s points, and where each one stands in it.
    pub fn points(
        &self,
        plane: Option<&GraphPointPlane>,
        assets: &[AssetEntry],
    ) -> (Vec<UiCollectionRow>, Vec<(String, GraphRect)>) {
        let [width, height] = [self.bounds[2], self.bounds[3]];
        let points = plane.map_or(&[][..], |plane| &plane.points);
        let held = self.drag.as_ref().map(|drag| drag.index);
        let row = |point: &GraphPlanePoint| {
            let label = if point.label_asset {
                asset_reference_label(assets, &point.label)
            } else {
                point.label.clone()
            };
            UiCollectionRow::new(point.index.to_string()).text("label", label)
        };
        let rect = |point: &GraphPlanePoint| {
            let [x, y] = self
                .preview
                .filter(|_| held == Some(point.index))
                .unwrap_or(point.normalized);
            let rect = GraphRect {
                x: x * width - POINT_RADIUS,
                y: (1.0 - y) * height - POINT_RADIUS,
                width: POINT_RADIUS * 2.0,
                height: POINT_RADIUS * 2.0,
            };
            (point.index.to_string(), rect)
        };
        (
            points.iter().map(row).collect(),
            points.iter().map(rect).collect(),
        )
    }
}

/// The text of the position `place` names, on the axes `plane` spans.
fn position_text(plane: &GraphPointPlane, [x, y]: [f32; 2]) -> String {
    let on = |t: f32, [min, max]: [f64; 2]| {
        ((min + (max - min) * f64::from(t)) * 1000.0).round() / 1000.0
    };
    if plane.two_axes {
        format!("{}, {}", on(x, plane.x_range), on(y, plane.y_range))
    } else {
        on(x, plane.x_range).to_string()
    }
}

impl Graph {
    pub(super) fn handle_plane(
        &mut self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        let id = event.authored_id();
        if id != "graph-point-plane" && id != "graph-plane-point" {
            return None;
        }
        let UiActionPayloadData::Pointer(pointer) = event.payload()? else {
            return None;
        };
        let at = [pointer.window_x, pointer.window_y];
        let panel = self.panel.as_ref()?;
        let plane = panel.point_plane.as_ref()?;
        match event.what() {
            (UiEventId::Press, UiEventPhase::Start)
                if pointer.button == UiPointerButton::Primary =>
            {
                let target = Target {
                    asset: panel.asset,
                    revision: panel.revision,
                    owner: plane.node.to_string(),
                    property: plane.list.clone(),
                    component: -1,
                };
                if id == "graph-plane-point" {
                    let index = event.item_text_key()?.parse().ok()?;
                    self.plane.cancel(&mut self.input.access);
                    self.plane.drag = Some(Drag {
                        source: event.source(),
                        window: event.window(),
                        index,
                        target,
                    });
                    self.input.access.push((event.source(), true));
                    return Some(Ok(()));
                }
                let field = plane.position.clone();
                let text = position_text(plane, self.plane.place(at, plane.two_axes));
                Some(commit_edit(target, session, move |session, target| {
                    session
                        .graphs_mut()
                        .add_graph_node_list_element_with(
                            &target.owner,
                            &target.property,
                            &field,
                            &text,
                        )
                        .0
                }))
            }
            (UiEventId::Hover, UiEventPhase::Update) => {
                self.plane
                    .drag
                    .as_ref()
                    .filter(|drag| drag.source == event.source())?;
                self.plane.preview = Some(self.plane.place(at, plane.two_axes));
                Some(Ok(()))
            }
            (UiEventId::Press, UiEventPhase::End) => {
                let drag = self
                    .plane
                    .drag
                    .as_ref()
                    .filter(|drag| drag.source == event.source())?;
                let (index, target) = (drag.index, drag.target.clone());
                let moved = self.plane.preview.take();
                self.plane.cancel(&mut self.input.access);
                let Some(moved) = moved else {
                    return Some(Ok(()));
                };
                let field = plane.position.clone();
                let text = position_text(plane, moved);
                Some(commit_edit(target, session, move |session, target| {
                    session
                        .graphs_mut()
                        .set_graph_node_list_element_by_text(
                            &target.owner,
                            &target.property,
                            index,
                            &[field.as_str()],
                            None,
                            &text,
                        )
                        .0
                }))
            }
            _ => None,
        }
    }

    pub(super) fn handle_variable(
        &self,
        event: &UiActionEvent,
        session: &SessionHandle,
    ) -> Option<Result<(), String>> {
        if event.what() != (UiEventId::Command, UiEventPhase::End) {
            return None;
        }
        match event.authored_id() {
            "graph-variable-add" => {
                let panel = self.panel.as_ref()?;
                let target = Target {
                    asset: panel.asset,
                    revision: panel.revision,
                    owner: String::new(),
                    property: event.item_text_key()?.to_owned(),
                    component: -1,
                };
                Some(commit_edit(target, session, |session, target| {
                    session
                        .graphs_mut()
                        .create_graph_variable(&target.property)
                        .0
                }))
            }
            "graph-variable-remove" => {
                let (_, target) = self.shown_property(event)?;
                Some(commit_edit(target, session, |session, target| {
                    session.graphs_mut().delete_graph_variable(&target.owner).0
                }))
            }
            _ => None,
        }
    }
}

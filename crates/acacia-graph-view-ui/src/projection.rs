mod edge;
mod node;
pub(crate) mod style;
mod telemetry;

use acacia_graph_view::{GraphView, GraphViewElementId, GraphViewState};
use acacia_ui_core::CompiledUiDocument;
use std::sync::LazyLock;
use {
    acacia_ui_api::{UiCollectionFieldId, UiCollectionId, UiCommandError, UiElementId},
    acacia_ui_mount::{MountedUiInstance, UiBindingValue, UiCollectionRecord, UiSelectionKey},
};

pub(crate) const TOP_BAR_HEIGHT: f32 = 36.0;
pub(crate) const NODE_HEADER_HEIGHT: f32 = 38.0;
pub(crate) const PORT_ROW_HEIGHT: f32 = 24.0;

pub(crate) fn document() -> &'static CompiledUiDocument {
    static DOCUMENT: LazyLock<CompiledUiDocument> = LazyLock::new(|| {
        CompiledUiDocument::from_bytes(include_bytes!(concat!(env!("OUT_DIR"), "/graph-view.uic")))
            .expect("build-compiled graph template")
    });
    &DOCUMENT
}

#[derive(Clone, Debug)]
pub(crate) struct ProjectedRecord {
    pub id: GraphViewElementId,
    pub record: UiCollectionRecord,
    pub styles: Vec<style::StyleChange>,
    pub classes: Vec<String>,
}

impl ProjectedRecord {
    fn new(state: &GraphViewState, id: GraphViewElementId) -> Self {
        let mut record = Self {
            id,
            record: UiCollectionRecord::new(key(id), Vec::new()),
            styles: Vec::new(),
            classes: Vec::new(),
        };
        telemetry::apply(&mut record, state, id);
        record
    }

    fn text(&mut self, name: &str, value: &str) {
        self.record.fields.push((
            UiCollectionFieldId::from_name(name),
            UiBindingValue::Text(value.to_owned()),
        ));
    }

    fn boolean(&mut self, name: &str, value: bool) {
        self.record.fields.push((
            UiCollectionFieldId::from_name(name),
            UiBindingValue::Boolean(value),
        ));
    }
}

/// Keyed content and typed presentation values for the fixed graph template.
#[derive(Clone, Debug)]
pub struct GraphViewUiProjection {
    title: String,
    domain: String,
    collections: Vec<(&'static str, Vec<ProjectedRecord>)>,
}

impl GraphViewUiProjection {
    /// Apply a frame while retaining the canvas and surviving record identities.
    pub fn apply(&self, state: &mut MountedUiInstance) -> Result<bool, UiCommandError> {
        let mut changed = false;
        for (name, records) in &self.collections {
            changed |= acacia_ui_mount::replace_presentation_collection(
                state,
                UiCollectionId::from_name(name),
                records.iter().map(|record| record.record.clone()).collect(),
            )?;
            let view = state
                .element_handle(name)
                .ok_or(UiCommandError::UnknownElement)?;
            for record in records {
                let locals: &[&str] = if *name == "elements" {
                    &["item", "node", "port"]
                } else {
                    &["item"]
                };
                for local in locals {
                    let handle = state
                        .collection_item_handle(view, &record.record.key, local)
                        .ok_or(UiCommandError::UnknownElement)?;
                    for &class in telemetry::CLASSES {
                        changed |= acacia_ui_mount::set_presentation_class(
                            state,
                            handle,
                            class,
                            record.classes.iter().any(|present| present == class),
                        )?;
                    }
                }
                for change in &record.styles {
                    let handle = state
                        .collection_item_handle(view, &record.record.key, change.local)
                        .ok_or(UiCommandError::UnknownElement)?;
                    let property = acacia_ui_style::longhand_id(change.property)
                        .ok_or(UiCommandError::PropertyNotWritable)?;
                    changed |= match &change.value {
                        Some(value) => acacia_ui_mount::set_presentation_style(
                            state,
                            handle,
                            property,
                            value,
                            &[],
                        )?,
                        None => acacia_ui_mount::clear_presentation_style(state, handle, property)?,
                    };
                }
            }
        }
        for (name, value) in [
            ("title", self.title.as_str()),
            ("domain", self.domain.as_str()),
        ] {
            let handle = state
                .element_handle(name)
                .ok_or(UiCommandError::UnknownElement)?;
            changed |= acacia_ui_mount::set_presentation_text(state, handle, value)?;
        }
        let panel = state
            .element_handle("variables-panel")
            .ok_or(UiCommandError::UnknownElement)?;
        let visible = self
            .collections
            .iter()
            .any(|(name, records)| *name == "variables" && !records.is_empty());
        changed |= acacia_ui_mount::set_presentation_visible(state, panel, visible)?;
        Ok(changed)
    }

    pub(crate) fn identities(
        &self,
        state: &MountedUiInstance,
    ) -> Vec<(UiElementId, GraphViewElementId)> {
        self.collections
            .iter()
            .flat_map(|(name, records)| {
                let view = state.element_handle(name);
                records.iter().filter_map(move |record| {
                    Some((
                        state.collection_item_handle(view?, &record.record.key, "item")?,
                        record.id,
                    ))
                })
            })
            .collect()
    }
}

pub fn project_graph_view(asset: &GraphView, state: &GraphViewState) -> GraphViewUiProjection {
    let groups = asset
        .groups()
        .iter()
        .map(|group| {
            let mut record = ProjectedRecord::new(state, GraphViewElementId::Group(group.id()));
            record.text("label", group.title());
            let bounds = group.bounds();
            record.styles.extend(style::rect(
                "item",
                screen_position_size([bounds[0], bounds[1]], [bounds[2], bounds[3]], state),
            ));
            record
        })
        .collect();
    let edges = asset
        .edges()
        .iter()
        .filter_map(|edge| edge::record(asset, state, edge))
        .collect();
    let notes = asset
        .notes()
        .iter()
        .map(|note| {
            let mut record = ProjectedRecord::new(state, GraphViewElementId::Note(note.id()));
            record.text("label", note.title().unwrap_or("Note"));
            record.text("body", note.text());
            record.styles.extend(style::rect(
                "item",
                screen_position_size(note.position(), note.size(), state),
            ));
            record
        })
        .collect();
    let elements = asset
        .nodes()
        .iter()
        .flat_map(|node| node::records(state, node))
        .collect();
    let variables = asset
        .variables()
        .iter()
        .map(|variable| {
            let id = GraphViewElementId::Variable(variable.id());
            let mut record = ProjectedRecord::new(state, id);
            record.text("label", variable.name());
            record.text(
                "preview",
                state
                    .telemetry(id)
                    .and_then(|value| value.value_preview())
                    .or_else(|| variable.value_preview())
                    .unwrap_or(variable.data_type().label()),
            );
            record
        })
        .collect();
    GraphViewUiProjection {
        title: asset.title().to_owned(),
        domain: format!("{} · v{}", asset.domain().label(), asset.domain_version()),
        collections: vec![
            ("groups", groups),
            ("edges", edges),
            ("notes", notes),
            ("elements", elements),
            ("variables", variables),
        ],
    }
}

pub(crate) fn key(id: GraphViewElementId) -> UiSelectionKey {
    let value = match id {
        GraphViewElementId::Node(id) => format!("node:{id}"),
        GraphViewElementId::Port(id) => format!("port:{id}"),
        GraphViewElementId::Edge(id) => format!("edge:{id}"),
        GraphViewElementId::Group(id) => format!("group:{id}"),
        GraphViewElementId::Note(id) => format!("note:{id}"),
        GraphViewElementId::Variable(id) => format!("variable:{id}"),
    };
    UiSelectionKey::Text(value)
}

pub(crate) fn screen_point(point: [f32; 2], state: &GraphViewState) -> [f32; 2] {
    [
        point[0] * state.zoom() + state.pan()[0],
        point[1] * state.zoom() + state.pan()[1] + TOP_BAR_HEIGHT,
    ]
}

pub(crate) fn screen_position_size(
    position: [f32; 2],
    size: [f32; 2],
    state: &GraphViewState,
) -> [f32; 4] {
    let point = screen_point(position, state);
    [
        point[0],
        point[1],
        size[0] * state.zoom(),
        size[1] * state.zoom(),
    ]
}

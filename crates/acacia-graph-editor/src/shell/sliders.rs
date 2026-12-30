use crate::graph_projection::GraphPropertyProjection;
use crate::snapshot::GraphSnapshot;
use acacia_core::Entity;
use acacia_editor_host::session_thread::SessionHandle;
use acacia_ui_api::{UICollectionKey, UIEvent};
use acacia_ui_controls::value_edit::ValueContext;
use acacia_ui_mount::dom::{Document, UICollectionRow};
use acacia_window::WindowInputFrames;

use super::editing::{Target, commit_value};
use acacia_editor_ui::{slider::Slider, ui_event};

pub(super) const ID: &str = "graph-property-slider";

#[derive(Clone)]
struct Active {
    key: String,
    target: Target,
    bound: f32,
    slider: Slider,
}

#[derive(Clone, Default)]
pub(super) struct Sliders {
    active: Option<Active>,
}

fn context(value: f32, target: &str) -> ValueContext<'_> {
    ValueContext {
        value,
        minimum: 0.0,
        maximum: 1.0,
        target,
    }
}

fn slider_element(doc: &Document<'_>, key: &str, id: &str) -> Option<Entity> {
    let view = doc.get_element_by_id("graph-items")?;
    doc.find_collection_item(&view, &UICollectionKey::Text(key.into()), id)
        .map(|el| el.entity())
}

impl Sliders {
    pub fn is_dragging(&self) -> bool {
        self.active.as_ref().is_some_and(|active| active.slider.dragging())
    }

    pub fn cancel(&mut self) -> bool {
        self.active.as_mut().is_some_and(|active| {
            active
                .slider
                .cancel(&context(active.bound, &active.target.stamp()))
                .is_some()
        })
    }

    pub fn observe(
        &mut self,
        doc: &Document<'_>,
        frames: &WindowInputFrames,
        session: &SessionHandle,
        hidden: bool,
    ) -> bool {
        let Some(active) = &mut self.active else {
            return false;
        };
        let state = session.read();
        if !state
            .snapshot
            .graph_panel()
            .graph_editor
            .as_ref()
            .is_some_and(|graph| active.target.current(graph))
        {
            active.slider.cancel(&context(active.bound, &active.target.stamp()));
            let updated = state
                .snapshot
                .graph_panel()
                .graph_editor
                .as_ref()
                .filter(|graph| graph.asset_id == active.target.asset)
                .and_then(|graph| {
                    let projection = crate::graph_surface::project_graph_snapshot(graph);
                    let row = projection.properties.iter().find(|row| {
                        row.owner_id() == active.target.owner
                            && row.property == active.target.property
                            && row.control_kind == "slider"
                    })?;
                    Some((graph.revision, row.value.parse().ok()?))
                });
            if let Some((revision, value)) = updated {
                active.target.revision = revision;
                active.bound = value;
            } else {
                self.active = None;
            }
            return true;
        }
        if hidden {
            return self.cancel();
        }
        active
            .slider
            .observe(&context(active.bound, &active.target.stamp()), doc, frames, |id| {
                slider_element(doc, &active.key, id)
            })
            .is_some()
    }

    pub fn handle(
        &mut self,
        event: &UIEvent,
        session: &SessionHandle,
        doc: &Document<'_>,
    ) -> Option<Result<(), acacia_editor_ui::actions::ShellActionError>> {
        if !matches!(event.authored_id(), ID | "graph-property-slider-input") {
            return None;
        }
        let key = ui_event::item_text_key(event)?;
        let state = session.read();
        let graph = state.snapshot.graph_panel().graph_editor.as_ref()?;
        let matches = self
            .active
            .as_ref()
            .is_some_and(|active| active.key == key && active.target.current(graph));
        if !matches {
            if !matches!(event.event_type(), "focus" | "pointerdown") || event.authored_id() != ID {
                return Some(Ok(()));
            }
            let (owner, property) = key.strip_prefix("property:")?.split_once(':')?;
            let projection = crate::graph_surface::project_graph_snapshot(graph);
            let row = projection
                .properties
                .iter()
                .find(|row| row.owner_id() == owner && row.property == property && row.control_kind == "slider")?;
            self.active = Some(Active {
                key: key.into(),
                target: Target {
                    asset: graph.asset_id,
                    revision: graph.revision,
                    owner: owner.into(),
                    property: property.into(),
                    component: -1,
                },
                bound: row.value.parse().ok()?,
                slider: Slider::new(ID),
            });
        }
        let active = self.active.as_mut()?;
        active.slider.measure(doc, |id| slider_element(doc, &active.key, id));
        let effect = active
            .slider
            .handle(event, &context(active.bound, &active.target.stamp()));
        let Some(value) = effect.and_then(|effect| effect.commit) else {
            return Some(Ok(()));
        };
        let result = commit_value(active.target.clone(), format!("{value:.6}"), session);
        if result.is_ok()
            && let Some(graph) = session.read().snapshot.graph_panel().graph_editor.as_ref()
            && graph.asset_id == active.target.asset
        {
            active.target.revision = graph.revision;
            active.bound = value;
        }
        Some(result)
    }

    pub fn row(&self, key: &str, property: Option<&GraphPropertyProjection>, row: UICollectionRow) -> UICollectionRow {
        let active = self.active.as_ref().filter(|active| active.key == key);
        let bound = property.map_or("", |property| property.value.as_str());
        let value = bound.parse().unwrap_or(0.0);
        let value = active.map_or(value, |active| {
            active.slider.value(&context(active.bound, &active.target.stamp()))
        });
        let editing = active.is_some_and(|active| active.slider.editing());
        row.number("slider-value", value.into())
            .flag("slider-editing", editing)
            .flag("slider-sliding", !editing)
            .text(
                "slider-draft",
                active.filter(|_| editing).map_or(bound, |active| active.slider.draft()),
            )
    }

    pub fn paint(&mut self, key: &str, doc: &Document<'_>) {
        if let Some(active) = self.active.as_mut().filter(|active| active.key == key) {
            active.slider.paint(doc, |id| slider_element(doc, key, id));
        }
    }
}

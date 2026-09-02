use std::collections::HashMap;

use acacia_app::{App, Plugin};
use acacia_core::Entity;
use acacia_ecs::{Phase, World};
use acacia_graph_view::{
    GraphView, GraphViewEdgeId, GraphViewElementId, GraphViewGroupId, GraphViewNodeId,
    GraphViewNoteId, GraphViewPlugin, GraphViewPortId, GraphViewSelectionMode, GraphViewVariableId,
    GraphViewer,
};
use acacia_loader::AssetServer;
use acacia_ui::{
    systems::replace_canvas_state_document, UICanvas, UiActionKind, UiActionPayloadData,
    UiActionStream, UiDocumentStore,
};

use crate::{project_graph_view, register_graph_view_descriptor, GraphViewUi};

const MIN_ZOOM: f32 = 0.05;
const MAX_ZOOM: f32 = 32.0;

struct GraphViewUiSystemsRegistered;

/// Installs immutable GraphView asset loading and its ordinary Acacia UI
/// projection. Add this plugin after [`acacia_ui::UiPlugin`].
pub struct GraphViewUiPlugin;

impl Plugin for GraphViewUiPlugin {
    fn build(&self, app: &mut App) {
        if !app.schedule.insert_marker::<GraphViewUiSystemsRegistered>() {
            return;
        }
        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        app.add_plugin(GraphViewPlugin);
        app.world.register_component::<GraphViewer>("GraphViewer");
        app.world.register_component::<GraphViewUi>("GraphViewUi");
        if let Some(registry) = app
            .world
            .get_resource_mut::<acacia_node::NodeComponentRegistry>()
        {
            register_graph_view_descriptor(registry);
        }
        // Projection runs before the UI plugin's LateUpdate mount/layout pass.
        app.add_exclusive_system(Phase::Update, graph_view_ui_system);
    }
}

/// Refresh gameplay graph surfaces and apply presentation-only interaction.
pub fn graph_view_ui_system(world: &mut World) {
    let interactions = collect_interactions(world);
    let mut updated_documents = Vec::new();

    world.query_each_mut::<(Entity, &mut GraphViewer, &mut GraphViewUi, &mut UICanvas), ()>(
        |(entity, graph, surface, canvas)| {
            let Some(asset) = graph.asset().get() else {
                return;
            };
            graph.state_mut().retain_for_asset(&asset);
            if surface.interactive() {
                if let Some(events) = interactions.get(&entity) {
                    apply_interactions(graph, &asset, events);
                }
            }

            if canvas.document.id() != surface.document().id() {
                surface.bind_canvas(canvas);
            }
            let projection = project_graph_view(&asset, graph.state());
            if surface.projected_markup() != projection.markup()
                && surface.replace_projected_markup(projection.markup().to_owned())
            {
                updated_documents.push((entity, surface.document().clone()));
            }
        },
    );

    let Some(store) = world.get_resource_mut::<UiDocumentStore>() else {
        return;
    };
    for (entity, document_handle) in updated_documents {
        let Some(document) = document_handle.get() else {
            continue;
        };
        if let Some(canvas_state) = store.get_mut(entity) {
            replace_canvas_state_document(canvas_state, &document);
        }
    }
}

#[derive(Clone, Copy)]
struct Interaction {
    kind: UiActionKind,
    target: InteractionTarget,
    delta: [f32; 2],
}

#[derive(Clone, Copy)]
enum InteractionTarget {
    Surface,
    Element(GraphViewElementId),
}

fn collect_interactions(world: &World) -> HashMap<Entity, Vec<Interaction>> {
    let Some(stream) = world.get_resource::<UiActionStream>() else {
        return HashMap::new();
    };
    let Some(store) = world.get_resource::<UiDocumentStore>() else {
        return HashMap::new();
    };
    let mut interactions = HashMap::<Entity, Vec<Interaction>>::new();
    // This projection runs in `Update`, one phase after the UI publishes the
    // frame's input, so the frame's own actions are the ones it reacts to.
    for record in stream.current_frame_actions() {
        let kind = record.event.kind;
        if !matches!(
            kind,
            UiActionKind::PointerEnter
                | UiActionKind::PointerExit
                | UiActionKind::Click
                | UiActionKind::Scroll
        ) {
            continue;
        }
        let Some(canvas) = store.get(record.canvas) else {
            continue;
        };
        let Some(target) = interaction_target(&canvas.dom, record.node) else {
            continue;
        };
        let delta = match record.event.payload.data() {
            Ok(UiActionPayloadData::Scroll(scroll)) => [scroll.delta_x, scroll.delta_y],
            _ => [0.0, 0.0],
        };
        interactions
            .entry(record.canvas)
            .or_default()
            .push(Interaction {
                kind,
                target,
                delta,
            });
    }
    interactions
}

fn interaction_target(dom: &acacia_ui::DomTree, mut index: u32) -> Option<InteractionTarget> {
    loop {
        let node = dom.nodes.get(index as usize)?;
        if let (Some(kind), Some(id)) = (
            node.attribute("data-graph-element-kind"),
            node.attribute("data-graph-element-id"),
        ) {
            if let Some(element) = parse_element_id(kind, id) {
                return Some(InteractionTarget::Element(element));
            }
        }
        if node.attribute("data-graph-surface") == Some("true") {
            return Some(InteractionTarget::Surface);
        }
        index = node.parent?;
    }
}

fn parse_element_id(kind: &str, id: &str) -> Option<GraphViewElementId> {
    match kind {
        "node" => id
            .parse::<GraphViewNodeId>()
            .ok()
            .map(GraphViewElementId::Node),
        "port" => id
            .parse::<GraphViewPortId>()
            .ok()
            .map(GraphViewElementId::Port),
        "edge" => id
            .parse::<GraphViewEdgeId>()
            .ok()
            .map(GraphViewElementId::Edge),
        "variable" => id
            .parse::<GraphViewVariableId>()
            .ok()
            .map(GraphViewElementId::Variable),
        "group" => id
            .parse::<GraphViewGroupId>()
            .ok()
            .map(GraphViewElementId::Group),
        "note" => id
            .parse::<GraphViewNoteId>()
            .ok()
            .map(GraphViewElementId::Note),
        _ => None,
    }
}

fn apply_interactions(graph: &mut GraphViewer, asset: &GraphView, events: &[Interaction]) {
    for event in events {
        match (event.kind, event.target) {
            (UiActionKind::PointerEnter, InteractionTarget::Element(element)) => {
                let _ = graph.state_mut().set_hovered(asset, Some(element));
            }
            (UiActionKind::PointerExit, InteractionTarget::Element(element)) => {
                if graph.state().hovered() == Some(element) {
                    let _ = graph.state_mut().set_hovered(asset, None);
                }
            }
            (UiActionKind::Click, InteractionTarget::Element(element)) => {
                let _ = graph
                    .state_mut()
                    .select(asset, element, GraphViewSelectionMode::Replace);
            }
            (UiActionKind::Scroll, _) => {
                let current_zoom = graph.state().zoom();
                let zoom_factor = (-event.delta[1] * 0.001).exp().clamp(0.5, 2.0);
                let next_zoom = (current_zoom * zoom_factor).clamp(MIN_ZOOM, MAX_ZOOM);
                let _ = graph.state_mut().set_zoom(next_zoom);
                if event.delta[0] != 0.0 {
                    let mut pan = graph.state().pan();
                    pan[0] -= event.delta[0];
                    let _ = graph.state_mut().set_pan(pan);
                }
            }
            _ => {}
        }
    }
}

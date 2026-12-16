use std::collections::HashMap;

use acacia_app::{App, Plugin};
use acacia_core::Entity;
use acacia_ecs::{Active, Phase, World};
use acacia_graph_view::{GraphView, GraphViewElementId, GraphViewPlugin, GraphViewSelectionMode, GraphViewer};
use acacia_loader::AssetServer;
use {
    acacia_events::EngineEventQueue,
    acacia_ui_api::{UIActionPayloadData, UIEventId, UIEventPhase},
    acacia_ui_mount::{UIActionQueueExt, UICanvas, UIDocumentStore},
};

use crate::{GraphViewUI, project_graph_view, register_graph_view_descriptor};

const MIN_ZOOM: f32 = 0.05;
const MAX_ZOOM: f32 = 32.0;

struct GraphViewUISystemsRegistered;

/// Installs immutable GraphView asset loading and its ordinary Acacia UI
/// projection. Add this plugin after `UIPlugin`.
pub struct GraphViewUIPlugin;

impl Plugin for GraphViewUIPlugin {
    fn build(&self, app: &mut App) {
        if !app.schedule.insert_marker::<GraphViewUISystemsRegistered>() {
            return;
        }
        if app.world.get_resource::<AssetServer>().is_none() {
            app.add_resource(AssetServer::new());
        }
        app.add_plugin(GraphViewPlugin);
        app.world.register_component::<GraphViewer>("GraphViewer");
        app.world.register_component::<GraphViewUI>("GraphViewUI");
        if let Some(registry) = app.world.get_resource_mut::<acacia_node::NodeComponentRegistry>() {
            register_graph_view_descriptor(registry);
        }
        // Projection runs before the UI plugin's LateUpdate mount/layout pass.
        app.add_exclusive_system(Phase::Update, graph_view_ui_system);
    }
}

/// Refresh gameplay graph surfaces and apply presentation-only interaction.
pub fn graph_view_ui_system(world: &mut World) {
    let interactions = collect_interactions(world);
    let mut projections = Vec::new();

    world.query_each_mut::<(Entity, &mut GraphViewer, &mut GraphViewUI, &mut UICanvas), Active, ()>(
        |(entity, graph, surface, canvas)| {
            let Some(asset) = graph.asset().get() else {
                return;
            };
            graph.state_mut().retain_for_asset(&asset);
            if surface.interactive()
                && let Some(events) = interactions.get(&entity)
            {
                apply_interactions(graph, &asset, events);
            }

            if canvas.document_id.id() != surface.document().id() {
                surface.bind_canvas(canvas);
            }
            let projection = project_graph_view(&asset, graph.state());
            projections.push((entity, projection));
        },
    );

    for (entity, projection) in projections {
        let identities = {
            let Some(store) = world.get_resource_mut::<UIDocumentStore>() else {
                return;
            };
            let Some(state) = store.get_mut(entity) else {
                continue;
            };
            if let Err(error) = projection.apply(state) {
                tracing::error!("GraphView presentation failed: {error:?}");
                continue;
            }
            projection.identities(state)
        };
        if let Some(surface) = world.get_component_mut::<GraphViewUI>(entity) {
            surface.identities = identities;
        }
    }
}

#[derive(Clone, Copy)]
struct Interaction {
    kind: (UIEventId, UIEventPhase),
    target: InteractionTarget,
    delta: [f32; 2],
}

#[derive(Clone, Copy)]
enum InteractionTarget {
    Surface,
    Element(GraphViewElementId),
}

fn collect_interactions(world: &World) -> HashMap<Entity, Vec<Interaction>> {
    let Some(stream) = world.get_resource::<EngineEventQueue>() else {
        return HashMap::new();
    };
    let Some(store) = world.get_resource::<UIDocumentStore>() else {
        return HashMap::new();
    };
    let mut interactions = HashMap::<Entity, Vec<Interaction>>::new();
    // This projection runs in `Update`, one phase after the UI publishes the
    // frame's input, so the frame's own actions are the ones it reacts to.
    for record in stream.current_frame_ui_actions() {
        let kind = record.event.what();
        if !matches!(
            kind,
            (UIEventId::Hover, UIEventPhase::Start)
                | (UIEventId::Hover, UIEventPhase::End)
                | (UIEventId::Click, UIEventPhase::End)
                | (UIEventId::Scroll, UIEventPhase::Update)
        ) {
            continue;
        }
        let Some(canvas) = store.get(record.canvas) else {
            continue;
        };
        if canvas.resolve(record.event.source).ok() != Some(record.node) {
            continue;
        }
        let Some(surface) = world.get_component::<GraphViewUI>(record.canvas) else {
            continue;
        };
        let Some(target) = interaction_target(canvas, &surface, record.node) else {
            continue;
        };
        let delta = match record.event.payload.data() {
            Ok(UIActionPayloadData::Scroll(scroll)) => [scroll.delta_x, scroll.delta_y],
            _ => [0.0, 0.0],
        };
        interactions
            .entry(record.canvas)
            .or_default()
            .push(Interaction { kind, target, delta });
    }
    interactions
}

fn interaction_target(
    state: &acacia_ui_mount::MountedUIInstance,
    surface: &GraphViewUI,
    mut index: u32,
) -> Option<InteractionTarget> {
    let view = state.view();
    loop {
        let live = view.live_node(index)?;
        let handle = state.identify(index);
        if let Some((_, id)) = surface.identities.iter().find(|(known, _)| *known == handle) {
            return Some(InteractionTarget::Element(*id));
        }
        if live.node().attribute("data-graph-surface") == Some("true") {
            return Some(InteractionTarget::Surface);
        }
        index = live.parent()?;
    }
}

fn apply_interactions(graph: &mut GraphViewer, asset: &GraphView, events: &[Interaction]) {
    for event in events {
        match (event.kind, event.target) {
            ((UIEventId::Hover, UIEventPhase::Start), InteractionTarget::Element(element)) => {
                let _ = graph.state_mut().set_hovered(asset, Some(element));
            }
            ((UIEventId::Hover, UIEventPhase::End), InteractionTarget::Element(element)) => {
                if graph.state().hovered() == Some(element) {
                    let _ = graph.state_mut().set_hovered(asset, None);
                }
            }
            ((UIEventId::Click, UIEventPhase::End), InteractionTarget::Element(element)) => {
                let _ = graph
                    .state_mut()
                    .select(asset, element, GraphViewSelectionMode::Replace);
            }
            ((UIEventId::Scroll, UIEventPhase::Update), _) => {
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

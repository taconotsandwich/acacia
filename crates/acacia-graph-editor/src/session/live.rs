use std::collections::BTreeMap;

use acacia_inspection::{InspectionRequest, InspectionTransport, InspectionUnavailable};
use uuid::Uuid;

use crate::live::{
    GraphLiveContext, GraphLiveState, GraphLiveTarget, STALE_GRAPH_MESSAGE, choose_debug_target,
    live_adapter_for_domain, short_entity_id,
};

use super::*;

impl<S: Borrow<EditorSession>> GraphSession<S> {
    /// Explicit debug-target entity pinned for the open graph, if any.
    pub fn graph_debug_target(&self) -> Option<Uuid> {
        self.graph().debug_target
    }

    /// Whether an active Play or remote inspection session is available.
    pub fn live_inspection_active(&self) -> bool {
        self.editor().active_inspection_session().is_some()
    }
}

impl<S: BorrowMut<EditorSession>> GraphSession<S> {
    /// Pin a running entity as the Graph panel's debug target, or clear the pin
    /// with `None` so selection falls back to the Hierarchy selection or the
    /// first running entity.
    pub fn set_graph_debug_target(&mut self, entity: Option<&str>) -> EditorCommandResult {
        let parsed = match entity {
            None => None,
            Some(raw) if raw.trim().is_empty() => None,
            Some(raw) => match raw.parse::<Uuid>() {
                Ok(id) => Some(id),
                Err(error) => {
                    return EditorCommandResult::failed(
                        format!("Invalid debug target entity id '{raw}': {error}"),
                        "graph",
                        EditorCommandErrorKind::Validation,
                        vec![EditorRefreshHint::Assets],
                    );
                }
            },
        };
        let session_id = self.editor().active_inspection_session();
        let domain = self.graph_mut();
        if domain.last_live_session != session_id {
            domain.last_live_session = session_id;
        }
        domain.debug_target = parsed;
        let message = match parsed {
            Some(id) => format!("Pinned graph debug target to {id}."),
            None => "Cleared graph debug target pin; following default target.".to_owned(),
        };
        EditorCommandResult::succeeded(message, "graph", vec![EditorRefreshHint::Assets])
    }

    /// Capture live runtime state for the currently open graph from the active
    /// Play or remote inspection session.
    ///
    /// Performs at most one inspection capture (for the open graph's domain).
    /// Returns [`GraphLiveState::inactive`] when no inspection session is
    /// active, no graph is open, or the open graph's domain has no registered
    /// [`crate::GraphLiveAdapter`].
    pub fn graph_live_state(&mut self) -> GraphLiveState {
        let Some(session_id) = self.editor().active_inspection_session() else {
            let domain = self.graph_mut();
            domain.last_live_session = None;
            domain.debug_target = None;
            return GraphLiveState::inactive();
        };
        if self.graph().last_live_session != Some(session_id) {
            let domain = self.graph_mut();
            domain.last_live_session = Some(session_id);
            domain.debug_target = None;
        }
        let Some((asset_id, document)) = self
            .graph()
            .session
            .as_ref()
            .map(|session| (session.asset_id(), session.source().graph().clone()))
        else {
            return GraphLiveState::inactive();
        };
        let Some(adapter) = live_adapter_for_domain(document.domain.key.as_str()) else {
            return GraphLiveState::inactive();
        };
        let request = InspectionRequest {
            session: session_id,
            domain: adapter.inspection_domain().to_owned(),
            query: Vec::new(),
        };
        let snapshot = match InspectionTransport::capture(self.editor_mut(), request) {
            Ok(snapshot) => snapshot,
            Err(InspectionUnavailable::NoSession | InspectionUnavailable::StaleSession { .. }) => {
                let domain = self.graph_mut();
                domain.last_live_session = None;
                domain.debug_target = None;
                return GraphLiveState::inactive();
            }
            Err(InspectionUnavailable::UnknownDomain { .. }) => {
                return GraphLiveState {
                    active: true,
                    pinned_target: self.graph().debug_target,
                    ..GraphLiveState::inactive()
                };
            }
            Err(error) => {
                return GraphLiveState {
                    active: true,
                    pinned_target: self.graph().debug_target,
                    diagnostic: Some(error.to_string()),
                    ..GraphLiveState::inactive()
                };
            }
        };

        let context = GraphLiveContext {
            asset_id,
            document: &document,
        };
        let mut reading = match adapter.map_snapshot(&context, &snapshot) {
            Ok(reading) => reading,
            Err(error) => {
                return GraphLiveState {
                    active: true,
                    frame: snapshot.frame,
                    pinned_target: self.graph().debug_target,
                    diagnostic: Some(error),
                    ..GraphLiveState::inactive()
                };
            }
        };
        reading.targets.sort_by_key(|target| target.entity);

        let entity_names = entity_display_names(self.editor());
        let target_ids: Vec<Uuid> = reading.targets.iter().map(|target| target.entity).collect();
        let targets: Vec<GraphLiveTarget> = reading
            .targets
            .iter()
            .map(|target| GraphLiveTarget {
                entity: target.entity,
                label: format_target_label(target.entity, entity_names.get(&target.entity).map(String::as_str)),
            })
            .collect();

        let hierarchy_selection: Vec<Uuid> = self
            .editor()
            .selected_node_ids()
            .iter()
            .filter_map(|id| id.parse::<Uuid>().ok())
            .collect();
        let pinned = self.graph().debug_target;
        let chosen_id = choose_debug_target(&target_ids, pinned, &hierarchy_selection);
        let chosen = chosen_id.and_then(|id| reading.targets.into_iter().find(|target| target.entity == id));

        let Some(chosen) = chosen else {
            return GraphLiveState {
                active: true,
                frame: snapshot.frame,
                targets,
                target: None,
                pinned_target: pinned,
                stale: false,
                running_revision: None,
                authored_revision: reading.authored_revision,
                nodes: BTreeMap::new(),
                edges: BTreeMap::new(),
                diagnostic: None,
            };
        };

        let diagnostic = chosen
            .diagnostic
            .or_else(|| chosen.stale.then(|| STALE_GRAPH_MESSAGE.to_owned()));
        GraphLiveState {
            active: true,
            frame: snapshot.frame,
            targets,
            target: Some(chosen.entity),
            pinned_target: pinned,
            stale: chosen.stale,
            running_revision: chosen.running_revision,
            authored_revision: reading.authored_revision,
            nodes: chosen.nodes,
            edges: chosen.edges,
            diagnostic,
        }
    }
}

fn entity_display_names(editor: &EditorSession) -> BTreeMap<Uuid, String> {
    let mut names = BTreeMap::new();
    let published = editor.snapshot_handle().read();
    for node in &published.snapshot.nodes {
        if let Ok(id) = node.id.parse::<Uuid>()
            && !node.name.is_empty()
        {
            names.insert(id, node.name.clone());
        }
    }
    if let Some(play_nodes) = published.snapshot.play_nodes.as_ref() {
        for node in play_nodes.iter() {
            if let Ok(id) = node.id.parse::<Uuid>()
                && !node.name.is_empty()
            {
                names.insert(id, node.name.clone());
            }
        }
    }
    names
}

fn format_target_label(entity: Uuid, name: Option<&str>) -> String {
    let short = short_entity_id(entity);
    match name {
        Some(name) if !name.is_empty() => format!("{name} ({short})"),
        _ => short,
    }
}

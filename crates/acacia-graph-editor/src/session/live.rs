use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_graph::{GraphLiveContext, GraphLiveState, GraphLiveTarget, STALE_GRAPH_MESSAGE};
use acacia_inspection::{InspectionRequest, InspectionTransport, InspectionUnavailable};
use uuid::Uuid;

use crate::live::{DynamicGraphLiveAdapter, choose_debug_target, short_entity_id};

use super::*;

impl<S: Borrow<EditorSession>> GraphSession<S> {
    /// Explicit debug-target entity pinned for `session_id`, if any.
    pub fn debug_target_for_session(&self, session_id: GraphSessionId) -> Option<Uuid> {
        self.graph().debug_targets.get(&session_id).copied()
    }

    /// Explicit debug-target entity pinned for the active graph session, if any.
    pub fn graph_debug_target(&self) -> Option<Uuid> {
        let session_id = self.graph().active?;
        self.debug_target_for_session(session_id)
    }

    /// Whether an active Play or remote inspection session is available.
    pub fn live_inspection_active(&self) -> bool {
        self.editor().active_inspection_session().is_some()
    }

    /// Whether any dynamic or static live adapter handles `graph_domain`.
    pub fn has_live_adapter(&self, graph_domain: &str) -> bool {
        self.graph().live_adapters.has_adapter(graph_domain)
    }

    /// Resolve the live adapter for `graph_domain` (dynamic first, static fallback).
    pub fn live_adapter_for_domain(&self, graph_domain: &str) -> Option<Arc<dyn DynamicGraphLiveAdapter>> {
        self.graph().live_adapters.adapter_for_domain(graph_domain)
    }
}

impl<S: BorrowMut<EditorSession>> GraphSession<S> {
    /// Register a dynamic live-state adapter for its graph domain, overriding
    /// any previously registered dynamic adapter or static `GRAPH_LIVE_ADAPTERS`
    /// entry for that domain. Cleared on project reset.
    pub fn register_live_adapter(
        &mut self,
        adapter: Arc<dyn DynamicGraphLiveAdapter>,
    ) -> Option<Arc<dyn DynamicGraphLiveAdapter>> {
        self.graph_mut().live_adapters.register(adapter)
    }

    /// Remove a dynamically registered live-state adapter for `graph_domain`.
    pub fn remove_live_adapter(&mut self, graph_domain: &str) -> Option<Arc<dyn DynamicGraphLiveAdapter>> {
        self.graph_mut().live_adapters.remove(graph_domain)
    }

    /// Clear every dynamically registered live-state adapter.
    pub fn clear_dynamic_live_adapters(&mut self) {
        self.graph_mut().live_adapters.clear();
    }

    /// Pin a running entity as `session_id`'s debug target, or clear the pin
    /// with `None` so selection falls back to the Hierarchy selection or the
    /// first running entity.
    pub fn set_debug_target_for_session(
        &mut self,
        session_id: GraphSessionId,
        entity: Option<&str>,
    ) -> EditorCommandResult {
        let parsed = match parse_debug_target(entity) {
            Ok(parsed) => parsed,
            Err(result) => return result,
        };
        if !self.graph().sessions.contains_key(&session_id) {
            return self.report_graph_error(
                "Set Graph debug target failed",
                GraphAuthoringError::UnknownSession(session_id),
            );
        }
        let inspection_session = self.editor().active_inspection_session();
        let domain = self.graph_mut();
        match inspection_session {
            Some(live_session) => {
                domain.last_live_sessions.insert(session_id, live_session);
            }
            None => {
                domain.last_live_sessions.remove(&session_id);
            }
        }
        match parsed {
            Some(id) => {
                domain.debug_targets.insert(session_id, id);
            }
            None => {
                domain.debug_targets.remove(&session_id);
            }
        }
        debug_target_result(parsed)
    }

    /// Pin a running entity as the active Graph session's debug target, or
    /// clear the pin with `None`.
    pub fn set_graph_debug_target(&mut self, entity: Option<&str>) -> EditorCommandResult {
        let parsed = match parse_debug_target(entity) {
            Ok(parsed) => parsed,
            Err(result) => return result,
        };
        let Some(session_id) = self.graph().active else {
            return debug_target_result(parsed);
        };
        let inspection_session = self.editor().active_inspection_session();
        let domain = self.graph_mut();
        match inspection_session {
            Some(live_session) => {
                domain.last_live_sessions.insert(session_id, live_session);
            }
            None => {
                domain.last_live_sessions.remove(&session_id);
            }
        }
        match parsed {
            Some(id) => {
                domain.debug_targets.insert(session_id, id);
            }
            None => {
                domain.debug_targets.remove(&session_id);
            }
        }
        debug_target_result(parsed)
    }

    /// Capture live runtime state for one open graph session from the active
    /// Play or remote inspection session.
    pub fn live_state_for_session(&mut self, session_id: GraphSessionId) -> GraphLiveState {
        let Some(inspection_session) = self.editor().active_inspection_session() else {
            let domain = self.graph_mut();
            domain.last_live_sessions.remove(&session_id);
            domain.debug_targets.remove(&session_id);
            return GraphLiveState::inactive();
        };
        if self.graph().last_live_sessions.get(&session_id).copied() != Some(inspection_session) {
            let domain = self.graph_mut();
            domain.last_live_sessions.insert(session_id, inspection_session);
            domain.debug_targets.remove(&session_id);
        }
        let Some((asset_id, document)) = self
            .graph()
            .session(session_id)
            .map(|session| (session.asset_id(), session.source().graph().clone()))
        else {
            return GraphLiveState::inactive();
        };
        let Some(adapter) = self
            .graph()
            .live_adapters
            .adapter_for_domain(document.domain.key.as_str())
        else {
            return GraphLiveState::inactive();
        };
        let request = InspectionRequest {
            session: inspection_session,
            domain: adapter.inspection_domain().to_owned(),
            query: Vec::new(),
        };
        let snapshot = match InspectionTransport::capture(self.editor_mut(), request) {
            Ok(snapshot) => snapshot,
            Err(InspectionUnavailable::NoSession | InspectionUnavailable::StaleSession { .. }) => {
                let domain = self.graph_mut();
                domain.last_live_sessions.remove(&session_id);
                domain.debug_targets.remove(&session_id);
                return GraphLiveState::inactive();
            }
            Err(InspectionUnavailable::UnknownDomain { .. }) => {
                return GraphLiveState {
                    active: true,
                    pinned_target: self.debug_target_for_session(session_id),
                    ..GraphLiveState::inactive()
                };
            }
            Err(error) => {
                return GraphLiveState {
                    active: true,
                    pinned_target: self.debug_target_for_session(session_id),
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
                    pinned_target: self.debug_target_for_session(session_id),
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
        let pinned = self.debug_target_for_session(session_id);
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

    /// Capture live runtime state for the currently active graph session from
    /// the active Play or remote inspection session.
    pub fn graph_live_state(&mut self) -> GraphLiveState {
        let Some(session_id) = self.graph().active else {
            if self.editor().active_inspection_session().is_none() {
                let domain = self.graph_mut();
                domain.last_live_sessions.clear();
                domain.debug_targets.clear();
            }
            return GraphLiveState::inactive();
        };
        self.live_state_for_session(session_id)
    }
}

fn parse_debug_target(entity: Option<&str>) -> Result<Option<Uuid>, EditorCommandResult> {
    match entity {
        None => Ok(None),
        Some(raw) if raw.trim().is_empty() => Ok(None),
        Some(raw) => raw.parse::<Uuid>().map(Some).map_err(|error| {
            EditorCommandResult::failed(
                format!("Invalid debug target entity id '{raw}': {error}"),
                "graph",
                EditorCommandErrorKind::Validation,
                vec![EditorRefreshHint::Assets],
            )
        }),
    }
}

fn debug_target_result(parsed: Option<Uuid>) -> EditorCommandResult {
    let message = match parsed {
        Some(id) => format!("Pinned graph debug target to {id}."),
        None => "Cleared graph debug target pin; following default target.".to_owned(),
    };
    EditorCommandResult::succeeded(message, "graph", vec![EditorRefreshHint::Assets])
}

fn entity_display_names(editor: &EditorSession) -> BTreeMap<Uuid, String> {
    editor.with_hierarchy_nodes(|nodes| {
        let mut names = BTreeMap::new();
        for node in nodes {
            if let Ok(id) = node.id.parse::<Uuid>()
                && !node.name.is_empty()
            {
                names.insert(id, node.name.clone());
            }
        }
        names
    })
}

fn format_target_label(entity: Uuid, name: Option<&str>) -> String {
    let short = short_entity_id(entity);
    match name {
        Some(name) if !name.is_empty() => format!("{name} ({short})"),
        _ => short,
    }
}

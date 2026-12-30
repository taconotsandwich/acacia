//! Domain context actions, dynamic search entries, and node previews for open
//! graph sessions.

use std::sync::Arc;

use acacia_editor::session::EditorCommandStatus;
use acacia_graph::{
    DescriptorRef, GRAPH_SOURCE_TYPE, GraphContextAction, GraphContextTarget, GraphNodePreviewAnswer,
    GraphNodePreviewMode, GraphNodePreviewPayload, GraphNodePreviewProvider, GraphNodePreviewRequest,
    NodeKindDescriptor,
};

use crate::preview::DetailedGraphNodePreviewProvider;

use super::*;

impl<S: Borrow<EditorSession>> GraphSession<S> {
    /// Custom context menu actions offered for `target` in the active session.
    pub fn context_actions(&self, target: &GraphContextTarget) -> Result<Vec<GraphContextAction>, GraphAuthoringError> {
        let session_id = self.resolve_session_id(None)?;
        self.context_actions_for_session(session_id, target)
    }

    /// Custom context menu actions offered for `target` in `session_id`.
    pub fn context_actions_for_session(
        &self,
        session_id: GraphSessionId,
        target: &GraphContextTarget,
    ) -> Result<Vec<GraphContextAction>, GraphAuthoringError> {
        let session = self
            .graph()
            .session(session_id)
            .ok_or(GraphAuthoringError::UnknownSession(session_id))?;
        self.graph()
            .schemas
            .context_actions(session.source().graph(), target)
            .map_err(|error| GraphAuthoringError::InvalidEdit(error.to_string()))
    }

    /// Dynamic search entries offered for `query` in the active session.
    pub fn search_entries(&self, query: &str) -> Result<Vec<NodeKindDescriptor>, GraphAuthoringError> {
        let session_id = self.resolve_session_id(None)?;
        self.search_entries_for_session(session_id, query)
    }

    /// Dynamic search entries offered for `query` in `session_id`.
    pub fn search_entries_for_session(
        &self,
        session_id: GraphSessionId,
        query: &str,
    ) -> Result<Vec<NodeKindDescriptor>, GraphAuthoringError> {
        let session = self
            .graph()
            .session(session_id)
            .ok_or(GraphAuthoringError::UnknownSession(session_id))?;
        self.graph()
            .schemas
            .search_entries(session.source().graph(), query)
            .map_err(|error| GraphAuthoringError::InvalidEdit(error.to_string()))
    }

    /// Lookup the registered node preview provider for `graph_domain`, if any.
    pub fn node_preview_provider(&self, graph_domain: &str) -> Option<Arc<dyn GraphNodePreviewProvider>> {
        self.graph().previews.provider_for_domain(graph_domain)
    }
}

impl<S: BorrowMut<EditorSession>> GraphSession<S> {
    /// Query inline node previews for the active session.
    pub fn node_previews(
        &mut self,
        nodes: Option<&[NodeId]>,
    ) -> Result<Vec<GraphNodePreviewAnswer>, GraphAuthoringError> {
        let session_id = self.resolve_session_id(None)?;
        self.node_previews_for_session(session_id, nodes)
    }

    /// Query inline node previews for `session_id`.
    ///
    /// When `nodes` is `Some`, returns one answer per requested node id (failing
    /// if any id is absent from the document). When `nodes` is `None`, queries
    /// every node whose schema declares a non-`None` [`GraphNodePreviewMode`].
    /// Logs a full failure report to the Console once each time a node
    /// transitions into [`GraphNodePreviewPayload::Failed`].
    pub fn node_previews_for_session(
        &mut self,
        session_id: GraphSessionId,
        nodes: Option<&[NodeId]>,
    ) -> Result<Vec<GraphNodePreviewAnswer>, GraphAuthoringError> {
        self.evaluate_node_previews(session_id, nodes)
            .map(|(answers, _)| answers)
    }

    pub(crate) fn evaluate_node_previews(
        &mut self,
        session_id: GraphSessionId,
        nodes: Option<&[NodeId]>,
    ) -> Result<(Vec<GraphNodePreviewAnswer>, bool), GraphAuthoringError> {
        let (asset_id, domain, targets, present_nodes) = {
            let session = self
                .graph()
                .session(session_id)
                .ok_or(GraphAuthoringError::UnknownSession(session_id))?;
            let asset_id = session.asset_id();
            let document = session.source().graph();
            let domain = document.domain.key.to_string();
            let schema = self.graph().schemas.get(&document.domain.key);
            let targets: Vec<(NodeId, DescriptorRef)> = match nodes {
                Some(ids) => ids
                    .iter()
                    .map(|&id| {
                        document
                            .node(id)
                            .map(|node| (node.id, node.kind.clone()))
                            .ok_or_else(|| GraphAuthoringError::InvalidElementId(id.to_string()))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                None => match schema {
                    Some(schema) => document
                        .nodes
                        .iter()
                        .filter(|node| schema.node_preview_mode(&node.kind.key) != GraphNodePreviewMode::None)
                        .map(|node| (node.id, node.kind.clone()))
                        .collect(),
                    None => Vec::new(),
                },
            };
            let present_nodes: Option<BTreeSet<NodeId>> = nodes
                .is_none()
                .then(|| document.nodes.iter().map(|node| node.id).collect());
            (asset_id, domain, targets, present_nodes)
        };

        if let Some(present_nodes) = present_nodes {
            self.graph_mut()
                .failing_previews
                .retain(|(sid, nid)| *sid != session_id || present_nodes.contains(nid));
        }

        let mut answers = Vec::with_capacity(targets.len());
        let mut logged_error = false;
        for (node_id, node_kind) in targets {
            let request = GraphNodePreviewRequest {
                session: session_id,
                asset_id,
                node: node_id,
                node_kind: node_kind.clone(),
            };
            let evaluation = self.graph().previews.evaluate(&domain, &request);
            match evaluation {
                Some(evaluation) => {
                    if let GraphNodePreviewPayload::Failed { message } = &evaluation.answer.payload {
                        if self.graph_mut().failing_previews.insert((session_id, node_id)) {
                            let detail = evaluation
                                .detail
                                .as_deref()
                                .filter(|text| !text.trim().is_empty())
                                .unwrap_or(message.as_str());
                            let report = if detail.contains('\n') {
                                format!("Graph node preview failed for {node_id} ({}):\n{detail}", node_kind.key)
                            } else {
                                format!("Graph node preview failed for {node_id} ({}): {detail}", node_kind.key)
                            };
                            self.editor_mut().edit_context().state().report_error(report, "graph");
                            logged_error = true;
                        }
                    } else {
                        self.graph_mut().failing_previews.remove(&(session_id, node_id));
                    }
                    answers.push(evaluation.answer);
                }
                None => {
                    self.graph_mut().failing_previews.remove(&(session_id, node_id));
                    answers.push(GraphNodePreviewAnswer {
                        node: node_id,
                        payload: GraphNodePreviewPayload::Unavailable,
                    });
                }
            }
        }
        Ok((answers, logged_error))
    }

    /// Register a dynamic [`GraphNodePreviewProvider`] for its graph domain.
    /// Cleared whenever the editor resets its project.
    pub fn register_node_preview_provider(
        &mut self,
        provider: Arc<dyn GraphNodePreviewProvider>,
    ) -> Option<Arc<dyn GraphNodePreviewProvider>> {
        self.clear_failing_previews_for_domain(provider.graph_domain());
        self.graph_mut().previews.register(provider)
    }

    pub(crate) fn register_detailed_node_preview_provider<P>(
        &mut self,
        provider: Arc<P>,
    ) -> Option<Arc<dyn GraphNodePreviewProvider>>
    where
        P: DetailedGraphNodePreviewProvider + 'static,
    {
        self.clear_failing_previews_for_domain(provider.graph_domain());
        self.graph_mut().previews.register_detailed(provider)
    }

    /// Remove the registered [`GraphNodePreviewProvider`] for `graph_domain`.
    pub fn remove_node_preview_provider(&mut self, graph_domain: &str) -> Option<Arc<dyn GraphNodePreviewProvider>> {
        self.clear_failing_previews_for_domain(graph_domain);
        self.graph_mut().previews.remove(graph_domain)
    }

    /// Clear every dynamically registered [`GraphNodePreviewProvider`].
    pub fn clear_node_preview_providers(&mut self) {
        let domain = self.graph_mut();
        domain.previews.clear();
        domain.failing_previews.clear();
    }

    fn clear_failing_previews_for_domain(&mut self, graph_domain: &str) {
        let domain = self.graph_mut();
        let matching_sessions: BTreeSet<GraphSessionId> = domain
            .sessions
            .iter()
            .filter(|(_, session)| session.source().graph().domain.key.as_str() == graph_domain)
            .map(|(&id, _)| id)
            .collect();
        domain
            .failing_previews
            .retain(|(session_id, _)| !matching_sessions.contains(session_id));
    }

    /// Execute a domain context menu action in the active session.
    pub fn execute_context_action(
        &mut self,
        action_id: &str,
        target: &GraphContextTarget,
    ) -> (EditorCommandResult, Option<GraphContextActionExecution>) {
        let Some(session_id) = self.graph().active else {
            return (
                self.report_graph_error("Graph context action failed", GraphAuthoringError::NoOpenGraph),
                None,
            );
        };
        self.execute_context_action_in_session(session_id, action_id, target)
    }

    /// Execute a domain context menu action in `session_id`: applies any
    /// returned commands atomically, then executes optional `open_asset` and
    /// `reveal_node` follow-ups.
    pub fn execute_context_action_in_session(
        &mut self,
        session_id: GraphSessionId,
        action_id: &str,
        target: &GraphContextTarget,
    ) -> (EditorCommandResult, Option<GraphContextActionExecution>) {
        let Some(session) = self.graph().session(session_id) else {
            return (
                self.report_graph_error(
                    "Graph context action failed",
                    GraphAuthoringError::UnknownSession(session_id),
                ),
                None,
            );
        };
        let document = session.source().graph().clone();
        let outcome = match self
            .graph()
            .schemas
            .execute_context_action(&document, action_id, target)
        {
            Ok(outcome) => outcome,
            Err(error) => {
                return (
                    self.report_graph_error(
                        "Graph context action failed",
                        GraphAuthoringError::InvalidEdit(error.to_string()),
                    ),
                    None,
                );
            }
        };

        let edit = if !outcome.commands.is_empty() {
            let (result, edit_outcome) =
                self.apply_graph_commands_in_session(session_id, format!("Graph action {action_id}"), outcome.commands);
            if result.status == EditorCommandStatus::Failed {
                return (result, None);
            }
            edit_outcome
        } else {
            None
        };

        if let Some(asset_id) = outcome.open_asset {
            let asset_str = asset_id.to_string();
            let is_graph = self
                .editor()
                .editor_state()
                .assets()
                .iter()
                .any(|asset| asset.id == asset_str && asset.data_type_name.as_deref() == Some(GRAPH_SOURCE_TYPE));
            if is_graph {
                let opened = self.open_graph_asset(&asset_str);
                if opened.status == EditorCommandStatus::Failed {
                    return (opened, None);
                }
            } else {
                self.editor_mut().edit_context().state().select_asset(&asset_str);
            }
        }

        if let Some((graph_id, node_id)) = outcome.reveal_node {
            let revealed = self.reveal_graph_node(&graph_id.to_string(), &node_id.to_string());
            if revealed.status == EditorCommandStatus::Failed {
                return (revealed, None);
            }
        }

        let summary = outcome
            .message
            .clone()
            .unwrap_or_else(|| format!("Executed Graph action {action_id}."));
        (
            EditorCommandResult::succeeded(summary, "graph", GRAPH_REFRESH_HINTS.to_vec()),
            Some(GraphContextActionExecution {
                edit,
                open_asset: outcome.open_asset,
                reveal_node: outcome.reveal_node,
                message: outcome.message,
            }),
        )
    }
}

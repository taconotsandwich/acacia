//! Domain context actions, dynamic search entries, and node previews for open
//! graph sessions.

use std::sync::Arc;

use acacia_editor::session::EditorCommandStatus;
use acacia_graph::{
    DescriptorRef, GRAPH_SOURCE_TYPE, GraphContextAction, GraphContextTarget, GraphNodePreviewAnswer,
    GraphNodePreviewMode, GraphNodePreviewPayload, GraphNodePreviewProvider, GraphNodePreviewRequest,
    NodeKindDescriptor,
};

use crate::extension_hooks::PluginNodePreviewProvider;
use crate::preview::{PreviewEvaluation, RegisteredPreviewProvider};

use super::*;

pub(crate) struct NodePreviewPlan {
    session_id: GraphSessionId,
    asset_id: acacia_core::AssetId,
    revision: u64,
    provider_generation: u64,
    provider: Option<RegisteredPreviewProvider>,
    targets: Vec<(NodeId, DescriptorRef)>,
    prune_missing: bool,
    is_panel: bool,
}

impl NodePreviewPlan {
    pub(crate) fn evaluate(&self) -> Vec<(NodeId, DescriptorRef, Option<PreviewEvaluation>)> {
        self.targets
            .iter()
            .map(|(node_id, node_kind)| {
                let evaluation = self.provider.as_ref().map(|provider| {
                    let request = GraphNodePreviewRequest {
                        session: self.session_id,
                        asset_id: self.asset_id,
                        node: *node_id,
                        node_kind: node_kind.clone(),
                    };
                    provider.evaluate(&request)
                });
                (*node_id, node_kind.clone(), evaluation)
            })
            .collect()
    }
}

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

    /// Whether a node preview provider is registered for `graph_domain`.
    pub fn has_node_preview_provider(&self, graph_domain: &str) -> bool {
        self.graph().previews.has_provider(graph_domain)
    }

    /// Last recorded preview failure message per node for `session_id`.
    pub(crate) fn failed_previews_for_session(&self, session_id: GraphSessionId) -> BTreeMap<NodeId, String> {
        self.graph()
            .failed_previews
            .iter()
            .filter(|((sid, _), _)| *sid == session_id)
            .map(|((_, node_id), message)| (*node_id, message.clone()))
            .collect()
    }

    /// Collect the provider and target nodes needed to evaluate previews for
    /// `session_id` without holding a session borrow across provider calls.
    pub(crate) fn plan_node_previews(
        &self,
        session_id: GraphSessionId,
        nodes: Option<&[NodeId]>,
    ) -> Result<NodePreviewPlan, GraphAuthoringError> {
        let session = self
            .graph()
            .session(session_id)
            .ok_or(GraphAuthoringError::UnknownSession(session_id))?;
        let asset_id = session.asset_id();
        let revision = session.revision();
        let document = session.source().graph();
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
        let provider_generation = self.graph().previews.generation();
        let provider = self.graph().previews.get(document.domain.key.as_str());
        Ok(NodePreviewPlan {
            session_id,
            asset_id,
            revision,
            provider_generation,
            provider,
            targets,
            prune_missing: nodes.is_none(),
            is_panel: false,
        })
    }

    /// Plan an inline preview evaluation for the active Graph panel when the
    /// active session has a preview provider and its `(asset, revision,
    /// provider generation)` stamp has not been evaluated yet.
    pub(crate) fn plan_panel_node_previews(&self) -> Option<NodePreviewPlan> {
        let session_id = self.graph().active?;
        let session = self.graph().session(session_id)?;
        let asset_id = session.asset_id();
        let revision = session.revision();
        let provider_generation = self.graph().previews.generation();
        let stamp = (asset_id, revision, provider_generation);
        if self.graph().panel_preview_stamps.get(&session_id) == Some(&stamp) {
            return None;
        }
        let document = session.source().graph();
        let provider = self.graph().previews.get(document.domain.key.as_str())?;
        let targets = match self.graph().schemas.get(&document.domain.key) {
            Some(schema) => document
                .nodes
                .iter()
                .filter(|node| schema.node_preview_mode(&node.kind.key) != GraphNodePreviewMode::None)
                .map(|node| (node.id, node.kind.clone()))
                .collect(),
            None => Vec::new(),
        };
        Some(NodePreviewPlan {
            session_id,
            asset_id,
            revision,
            provider_generation,
            provider: Some(provider),
            targets,
            prune_missing: true,
            is_panel: true,
        })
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
            .map(|(answers, _, _)| answers)
    }

    pub(crate) fn evaluate_node_previews(
        &mut self,
        session_id: GraphSessionId,
        nodes: Option<&[NodeId]>,
    ) -> Result<(Vec<GraphNodePreviewAnswer>, bool, bool), GraphAuthoringError> {
        let plan = self.plan_node_previews(session_id, nodes)?;
        let results = plan.evaluate();
        Ok(self.record_node_preview_results(&plan, results))
    }

    /// Apply preview evaluation results to `failed_previews`, log new failure
    /// transitions to the Console, and stamp panel evaluations whose document
    /// and provider generation still match `plan`.
    pub(crate) fn record_node_preview_results(
        &mut self,
        plan: &NodePreviewPlan,
        results: Vec<(NodeId, DescriptorRef, Option<PreviewEvaluation>)>,
    ) -> (Vec<GraphNodePreviewAnswer>, bool, bool) {
        let live_nodes: Option<BTreeSet<NodeId>> = self
            .graph()
            .session(plan.session_id)
            .filter(|session| session.asset_id() == plan.asset_id)
            .map(|session| session.source().graph().nodes.iter().map(|node| node.id).collect());

        let mut failed_changed = false;
        if let Some(present_nodes) = live_nodes.as_ref()
            && plan.prune_missing
        {
            let domain = self.graph_mut();
            let before = domain.failed_previews.len();
            domain
                .failed_previews
                .retain(|(sid, nid), _| *sid != plan.session_id || present_nodes.contains(nid));
            if domain.failed_previews.len() != before {
                failed_changed = true;
            }
        }

        let mut answers = Vec::with_capacity(results.len());
        let mut logged_error = false;
        for (node_id, node_kind, evaluation) in results {
            let still_present = live_nodes.as_ref().is_some_and(|nodes| nodes.contains(&node_id));
            match evaluation {
                Some(evaluation) => {
                    if still_present {
                        if let GraphNodePreviewPayload::Failed { message } = &evaluation.answer.payload {
                            let previous = self
                                .graph_mut()
                                .failed_previews
                                .insert((plan.session_id, node_id), message.clone());
                            if previous.as_deref() != Some(message.as_str()) {
                                failed_changed = true;
                            }
                            if previous.is_none() {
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
                        } else if self
                            .graph_mut()
                            .failed_previews
                            .remove(&(plan.session_id, node_id))
                            .is_some()
                        {
                            failed_changed = true;
                        }
                    }
                    answers.push(evaluation.answer);
                }
                None => {
                    if still_present
                        && self
                            .graph_mut()
                            .failed_previews
                            .remove(&(plan.session_id, node_id))
                            .is_some()
                    {
                        failed_changed = true;
                    }
                    answers.push(GraphNodePreviewAnswer {
                        node: node_id,
                        payload: GraphNodePreviewPayload::Unavailable,
                    });
                }
            }
        }

        if plan.is_panel {
            let still_current = self
                .graph()
                .session(plan.session_id)
                .is_some_and(|session| session.asset_id() == plan.asset_id && session.revision() == plan.revision)
                && self.graph().previews.generation() == plan.provider_generation;
            if still_current {
                self.graph_mut().panel_preview_stamps.insert(
                    plan.session_id,
                    (plan.asset_id, plan.revision, plan.provider_generation),
                );
            }
        }

        (answers, logged_error, failed_changed)
    }

    /// Register a dynamic [`GraphNodePreviewProvider`] for its graph domain.
    /// Cleared whenever the editor resets its project.
    pub fn register_node_preview_provider(&mut self, provider: Arc<dyn GraphNodePreviewProvider>) -> bool {
        self.clear_preview_state_for_domain(provider.graph_domain());
        self.graph_mut().previews.register(provider)
    }

    pub(crate) fn register_plugin_node_preview_provider(&mut self, provider: Arc<PluginNodePreviewProvider>) -> bool {
        self.clear_preview_state_for_domain(provider.graph_domain());
        self.graph_mut().previews.register_plugin(provider)
    }

    /// Remove the registered [`GraphNodePreviewProvider`] for `graph_domain`.
    pub fn remove_node_preview_provider(&mut self, graph_domain: &str) -> bool {
        self.clear_preview_state_for_domain(graph_domain);
        self.graph_mut().previews.remove(graph_domain)
    }

    /// Clear every dynamically registered [`GraphNodePreviewProvider`].
    pub fn clear_node_preview_providers(&mut self) {
        let domain = self.graph_mut();
        domain.previews.clear();
        domain.failed_previews.clear();
        domain.panel_preview_stamps.clear();
    }

    fn clear_preview_state_for_domain(&mut self, graph_domain: &str) {
        let domain = self.graph_mut();
        let matching_sessions: BTreeSet<GraphSessionId> = domain
            .sessions
            .iter()
            .filter(|(_, session)| session.source().graph().domain.key.as_str() == graph_domain)
            .map(|(&id, _)| id)
            .collect();
        domain
            .failed_previews
            .retain(|(session_id, _), _| !matching_sessions.contains(session_id));
        domain
            .panel_preview_stamps
            .retain(|session_id, _| !matching_sessions.contains(session_id));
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

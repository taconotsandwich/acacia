use super::*;
use crate::session::GraphEditing;
use acacia_editor::package::{
    NEW_ASSET_TEMPLATES, NewAssetTemplateProvider, SESSION_LIFECYCLE_HOOKS, SessionEvent,
    SessionLifecycleHooks,
};

#[linkme::distributed_slice(SESSION_LIFECYCLE_HOOKS)]
static GRAPH_LIFECYCLE: SessionLifecycleHooks = SessionLifecycleHooks {
    package: "acacia-graph",
    event: |session, event| {
        let mut graphs = session.graphs_mut();
        match event {
            SessionEvent::AssetSelected(id) => {
                if let Err(error) = graphs.sync_graph_for_selected_asset(id) {
                    let message = format!("Asset selected, but Graph open failed: {error}");
                    graphs
                        .editor_mut()
                        .edit_context()
                        .report_error(&message, "graph");
                    return Some(EditorCommandResult::failed(
                        message,
                        "graph",
                        EditorCommandErrorKind::Asset,
                        GRAPH_REFRESH_HINTS.to_vec(),
                    ));
                }
            }
            SessionEvent::SelectionChanged => {
                graphs.clear_graph_session();
            }
            SessionEvent::AssetsChanged => graphs.sync_graph_session_after_assets_changed(),
            SessionEvent::HistoryReplayed(replay) => {
                graphs.reload_graph_after_history_replay(replay)
            }
        }
        None
    },
};

#[linkme::distributed_slice(NEW_ASSET_TEMPLATES)]
static GRAPH_TEMPLATE: NewAssetTemplateProvider = NewAssetTemplateProvider {
    package: "acacia-graph",
    kind: "graph",
    folder: "graphs",
    name: |session, template| {
        session
            .graphs()
            .graph_template(template)
            .map(|template| template.display_name.replace(' ', ""))
    },
    create: |session, template, name| {
        let (result, id) = session
            .graphs_mut()
            .create_graph_from_template(template, name);
        let path = id.and_then(|id| {
            session
                .assets()
                .iter()
                .find(|asset| asset.id == id)
                .map(|asset| asset.path.clone())
        });
        (result, path)
    },
};

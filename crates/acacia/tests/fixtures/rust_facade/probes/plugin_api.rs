use acacia::{
    editor::{
        EditorEvents,
        assets::{AssetPostprocessor, ImporterMetadata},
        authoring::EditorTools,
        build::BuildPipeline,
        graphs::{
            GraphEditor, GraphLiveAdapter, GraphLiveContext, GraphLiveReading, GraphLiveSnapshot,
            GraphNodePreviewAnswer, GraphNodePreviewPayload, GraphNodePreviewProvider, GraphNodePreviewRequest,
            GraphSchema, GraphSchemaProvider, GraphSessionHandle, graph_live_adapter, graph_node_preview_provider,
            graph_schema,
        },
        inspection::FieldDrawer,
        persistence::SaveBrowser,
        settings::SettingsPage,
        viewports::EditorGizmos,
        windows::EditorWindows,
    },
    plugin::{EditorService, NativeImporterManifest, PluginExport},
};

#[derive(Default)]
struct ProbeGraphSchema;

#[graph_schema("probe.graph")]
impl GraphSchemaProvider for ProbeGraphSchema {
    fn schema(&self) -> GraphSchema {
        unimplemented!()
    }
}

#[derive(Default)]
struct ProbeGraphLiveAdapter;

#[graph_live_adapter("probe.graph")]
impl GraphLiveAdapter for ProbeGraphLiveAdapter {
    fn graph_domain(&self) -> &str {
        "probe.graph"
    }

    fn inspection_domain(&self) -> &str {
        "probe.runtime"
    }

    fn map_snapshot(
        &self,
        _context: &GraphLiveContext<'_>,
        _snapshot: &GraphLiveSnapshot,
    ) -> Result<GraphLiveReading, Box<dyn std::error::Error + Send + Sync>> {
        Ok(GraphLiveReading::default())
    }
}

#[derive(Default)]
struct ProbeGraphNodePreviewProvider;

#[graph_node_preview_provider("probe.graph")]
impl GraphNodePreviewProvider for ProbeGraphNodePreviewProvider {
    fn graph_domain(&self) -> &str {
        "probe.graph"
    }

    fn preview(&self, request: &GraphNodePreviewRequest) -> GraphNodePreviewAnswer {
        GraphNodePreviewAnswer {
            node: request.node,
            payload: GraphNodePreviewPayload::Unavailable,
        }
    }
}

fn _asset_postprocessor<T: AssetPostprocessor>() {}
fn _field_drawer<T: FieldDrawer>() {}
fn _settings_page<T: SettingsPage>() {}
fn _graph_schema<T: GraphSchemaProvider>() {}
fn _graph_live<T: GraphLiveAdapter>() {}
fn _graph_preview<T: GraphNodePreviewProvider>() {}

fn main() {
    let _ = std::any::TypeId::of::<EditorEvents>();
    let _ = std::any::TypeId::of::<ImporterMetadata>();
    let _ = std::any::TypeId::of::<EditorTools>();
    let _ = std::any::TypeId::of::<BuildPipeline>();
    let _ = std::any::TypeId::of::<GraphEditor>();
    let _ = std::any::TypeId::of::<GraphSessionHandle>();
    let _ = std::any::TypeId::of::<SaveBrowser>();
    let _ = std::any::TypeId::of::<EditorGizmos>();
    let _ = std::any::TypeId::of::<EditorWindows>();
    let _ = std::any::TypeId::of::<EditorService>();
    let _ = std::any::TypeId::of::<NativeImporterManifest>();
    let _ = std::any::TypeId::of::<PluginExport>();
    _graph_schema::<ProbeGraphSchema>();
    _graph_live::<ProbeGraphLiveAdapter>();
    _graph_preview::<ProbeGraphNodePreviewProvider>();
}

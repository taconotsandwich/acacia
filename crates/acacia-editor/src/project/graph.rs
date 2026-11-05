use std::path::PathBuf;

use acacia_asset::ProjectImportStore;
use acacia_core::AssetId;
use acacia_graph::{GraphDocument, GraphSourceDocument, TransactionId};
use acacia_import::ProjectImportService;

use crate::EditorTransactionId;
use crate::graph_authoring::{GraphAuthoringError, GraphImportState};
use crate::state::EditorState;

use super::paths::{
    open_project_dir_from_state, resolve_asset_source_file, source_path_from_registry_path,
    write_project_file_atomically,
};
use super::{
    AssetFileRewrite, AssetFilesystemOperation, AssetLifecycleScan, EditorProjectError,
    ProjectImportOptions, asset_entries_from_store, begin_journaled_asset_write,
    committed_generation, import_project_file,
};
#[cfg(feature = "editor-package-acacia-rendering")]
use super::{import_project_asset, normalize_asset_stem};

pub(crate) struct GraphEditCommit {
    pub(crate) operation: AssetFilesystemOperation,
    pub(crate) source: GraphSourceDocument,
    pub(crate) import_state: GraphImportState,
}

pub(crate) fn open_graph_asset_source(
    state: &EditorState,
    asset_id: &str,
) -> Result<(AssetId, PathBuf, GraphSourceDocument), GraphAuthoringError> {
    let id = asset_id
        .parse::<AssetId>()
        .map_err(|_| GraphAuthoringError::InvalidAssetId(asset_id.to_string()))?;
    let asset = state
        .assets()
        .iter()
        .find(|asset| asset.id == asset_id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    if asset.data_type_name.as_deref() != Some(acacia_graph::GRAPH_SOURCE_TYPE) {
        return Err(GraphAuthoringError::NotGraphAsset(asset_id.to_string()));
    }

    let project_dir = open_project_dir_from_state(state)?;
    let source_path = source_path_from_registry_path(&asset.path);
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(source_path.clone()))?;
    let source = GraphSourceDocument::parse(&std::fs::read(&source_file)?)?;
    Ok((id, source_file, source))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn commit_graph_edit_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: AssetId,
    expected_source_path: &std::path::Path,
    expected_source_bytes: &[u8],
    transaction: TransactionId,
    label: String,
    candidate: &GraphDocument,
) -> Result<GraphEditCommit, GraphAuthoringError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let entry = write
        .registry()
        .lookup(asset_id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let source_path = source_path_from_registry_path(entry.path());
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(source_path.clone()))?;
    if source_file != expected_source_path {
        return Err(GraphAuthoringError::ExternalSourceChange(
            source_file.display().to_string(),
        ));
    }

    let current_bytes = std::fs::read(&source_file)?;
    if current_bytes != expected_source_bytes {
        return Err(GraphAuthoringError::ExternalSourceChange(
            source_file.display().to_string(),
        ));
    }
    let current_source = GraphSourceDocument::parse(&current_bytes)?;
    let updated_source = current_source.apply_document_change(candidate)?;
    let after_bytes = updated_source.source_bytes().to_vec();

    write_project_file_atomically(&source_file, &after_bytes)?;
    drop(write);
    let import_state =
        match import_project_file(service, &source_file, ProjectImportOptions::new(true)) {
            Ok(_) => GraphImportState::Imported,
            Err(error) => GraphImportState::Failed(error.to_string()),
        };

    let store = match ProjectImportStore::open(&project_dir) {
        Ok(store) => store,
        Err(error) => {
            rollback_graph_source(
                service,
                &source_file,
                &current_bytes,
                &before_generation_sha256,
                &before_generation_sha256,
            )?;
            return Err(EditorProjectError::from(error).into());
        }
    };
    let after_generation_sha256 = committed_generation(&store)?;
    let assets =
        match asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast) {
            Ok(assets) => assets,
            Err(error) => {
                rollback_graph_source(
                    service,
                    &source_file,
                    &current_bytes,
                    &after_generation_sha256,
                    &before_generation_sha256,
                )?;
                return Err(error.into());
            }
        };
    let editor_transaction = EditorTransactionId::from_uuid(transaction.uuid());
    state.record_asset_filesystem_edit_in_transaction(editor_transaction, label.clone(), assets);
    state.report_info(format!("{label}."), "graph");

    Ok(GraphEditCommit {
        operation: AssetFilesystemOperation {
            transaction_id: editor_transaction,
            label,
            project_dir,
            before_generation_sha256,
            after_generation_sha256,
            moves: Vec::new(),
            rewrites: vec![AssetFileRewrite {
                file: source_file.clone(),
                reimport_file: source_file,
                asset_id,
                before_bytes: current_bytes,
                after_bytes,
            }],
        },
        source: updated_source,
        import_state,
    })
}

fn rollback_graph_source(
    service: &ProjectImportService,
    source_file: &std::path::Path,
    bytes: &[u8],
    expected_generation_sha256: &acacia_asset::Sha256Digest,
    generation_sha256: &acacia_asset::Sha256Digest,
) -> Result<(), EditorProjectError> {
    let activation =
        service.prepare_generation_activation(expected_generation_sha256, generation_sha256)?;
    write_project_file_atomically(source_file, bytes)?;
    activation.commit()?;
    Ok(())
}

#[cfg(feature = "editor-package-acacia-rendering")]
pub fn create_shader_graph_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
) -> Result<(String, AssetId), GraphAuthoringError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/graphs/{stem}.acaciadata");
    let source_file = project_dir.join(&relative_path);
    if source_file.exists() {
        return Err(EditorProjectError::AssetPathExists(source_file.display().to_string()).into());
    }
    if let Some(parent) = source_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let source = default_unlit_shader_graph()?;
    write_project_file_atomically(&source_file, source.source_bytes())?;
    let asset_id = match import_project_asset(service, state, &relative_path, false) {
        Ok(asset_id) => asset_id,
        Err(error) => {
            let _ = std::fs::remove_file(&source_file);
            return Err(error.into());
        }
    };
    state.report_info(format!("Created Shader Graph {stem}."), "graph");
    Ok((relative_path, asset_id))
}

#[cfg(feature = "editor-package-acacia-rendering")]
fn default_unlit_shader_graph() -> Result<GraphSourceDocument, acacia_graph::GraphSourceError> {
    use acacia_graph::{
        EdgeId, GraphEdge, GraphEndpoint, GraphId, GraphNode, GraphPort, GraphValue, NodeId,
        PortCapacity, PortDirection, PortId, descriptor,
    };
    use acacia_shader::{
        SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphDescriptorKeys as Keys, shader_graph_domain,
    };

    let descriptor = |key: &str| descriptor(key).expect("static Shader Graph key is valid");
    let color_port = GraphPort {
        id: PortId::new(),
        definition: descriptor(Keys::PORT_CONSTANT_COLOR_VALUE),
        direction: PortDirection::Output,
        data_type: descriptor(Keys::TYPE_COLOR),
        capacity: PortCapacity::Multi,
        default_value: None,
        order: 0,
        extensions: Default::default(),
    };
    let mut color = GraphNode {
        id: NodeId::new(),
        kind: descriptor(Keys::NODE_CONSTANT_COLOR),
        kind_version: 1,
        position: [64.0, 96.0],
        authored_size: None,
        parent: None,
        properties: Default::default(),
        ports: vec![color_port.clone()],
        extensions: Default::default(),
    };
    color.properties.insert(
        descriptor(Keys::PROPERTY_VALUE).key,
        GraphValue::Color([0.18, 0.48, 0.92, 1.0]),
    );
    let output_port = GraphPort {
        id: PortId::new(),
        definition: descriptor(Keys::PORT_UNLIT_COLOR),
        direction: PortDirection::Input,
        data_type: descriptor(Keys::TYPE_COLOR),
        capacity: PortCapacity::Single,
        default_value: None,
        order: 0,
        extensions: Default::default(),
    };
    let output = GraphNode {
        id: NodeId::new(),
        kind: descriptor(Keys::NODE_OUTPUT_UNLIT),
        kind_version: 1,
        position: [408.0, 96.0],
        authored_size: None,
        parent: None,
        properties: Default::default(),
        ports: vec![output_port.clone()],
        extensions: Default::default(),
    };
    let edge = GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_VALUE),
        from: GraphEndpoint {
            node: color.id,
            port: Some(color_port.id),
        },
        to: GraphEndpoint {
            node: output.id,
            port: Some(output_port.id),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    };
    let mut graph = GraphDocument::new(
        GraphId::new(),
        shader_graph_domain(),
        SHADER_GRAPH_DOMAIN_VERSION,
    );
    graph.nodes = vec![color, output];
    graph.edges = vec![edge];
    GraphSourceDocument::from_graph(graph)
}

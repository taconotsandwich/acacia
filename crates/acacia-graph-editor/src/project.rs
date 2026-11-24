use std::path::PathBuf;

use acacia_core::AssetId;
use acacia_graph::{GraphDocument, GraphSourceDocument, TransactionId};
use acacia_import::ProjectImportService;

use crate::graph_authoring::{GraphAuthoringError, GraphImportState};
use acacia_editor::state::EditorState;

use acacia_editor::project::asset_document::transaction::AssetDocumentEdit;
use acacia_editor::project::{
    AssetDocument, AssetFilesystemOperation, EditorProjectError, import_project_asset, normalize_asset_stem,
    write_project_asset_bytes_journaled, write_project_file_atomically,
};
use acacia_editor::project::{open_project_dir_from_state, resolve_asset_source_file, source_path_from_registry_path};

pub(crate) struct GraphEditCommit {
    pub(crate) operation: AssetFilesystemOperation,
    pub(crate) source: GraphSourceDocument,
    pub(crate) import_state: GraphImportState,
}

/// The file a registered asset was authored in, when the open project holds it.
pub(crate) fn asset_source_file(state: &EditorState, registry_path: &str) -> Option<PathBuf> {
    let project_dir = open_project_dir_from_state(state).ok()?;
    let source_path = source_path_from_registry_path(registry_path);
    resolve_asset_source_file(&project_dir, &source_path).ok()?
}

pub fn open_graph_asset_source(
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
    let mut source = None;
    let edit = AssetDocumentEdit {
        transaction_id: acacia_editor::EditorTransactionId::from_uuid(transaction.value()),
        label,
        source: "graph",
    };
    let (operation, import_error) = AssetDocument::open(state, &asset_id.to_string())?.rewrite_in_transaction(
        service,
        state,
        edit,
        |source_file, current_bytes| {
            if source_file != expected_source_path || current_bytes != expected_source_bytes {
                return Err(GraphAuthoringError::ExternalSourceChange(
                    source_file.display().to_string(),
                ));
            }
            let current = GraphSourceDocument::parse(current_bytes)?;
            let updated = current.apply_document_change(candidate)?;
            let bytes = updated.source_bytes().to_vec();
            source = Some(updated);
            Ok(bytes)
        },
    )?;
    Ok(GraphEditCommit {
        operation,
        source: source.expect("a committed edit rewrote its source"),
        import_state: import_error.map_or(GraphImportState::Imported, GraphImportState::Failed),
    })
}

/// Write the document `template` starts as, named after the asset, as the
/// new Graph source `assets/graphs/<name>.acaciadata` and import it, as one
/// undo step: undo moves the new source out of the project, as it does any
/// file an edit created.
pub fn create_graph_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
    template: &acacia_graph::GraphTemplate,
) -> Result<(String, AssetId, AssetFilesystemOperation), GraphAuthoringError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/graphs/{stem}.acaciadata");
    let source_file = project_dir.join(&relative_path);
    if source_file.exists() {
        return Err(EditorProjectError::AssetPathExists(source_file.display().to_string()).into());
    }
    let source = GraphSourceDocument::from_graph(template.instantiate(&stem))?;
    let (operation, asset_id) = write_project_asset_bytes_journaled(
        service,
        state,
        &relative_path,
        source.source_bytes(),
        &format!("Create Graph {stem}"),
    )?;
    Ok((relative_path, asset_id, operation))
}

pub(crate) fn create_shader_graph_material_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
    graph_asset: &str,
) -> Result<(String, AssetId), GraphAuthoringError> {
    let (_, graph_file, graph_source) = open_graph_asset_source(state, graph_asset)?;
    if graph_source.graph().domain.key.as_str() != acacia_shader::SHADER_GRAPH_DOMAIN_KEY {
        return Err(GraphAuthoringError::InvalidEdit(format!(
            "asset '{graph_asset}' is not a Shader Graph"
        )));
    }

    let project_dir = open_project_dir_from_state(state)?;
    let graph_path = graph_file
        .strip_prefix(&project_dir)
        .map_err(|_| EditorProjectError::InvalidAssetPath(graph_asset.to_owned()))?
        .to_string_lossy();
    let material_key = acacia_asset::AssetKey::project(format!("{graph_path}#graph/material.acaciadata"))
        .map_err(|_| EditorProjectError::InvalidAssetPath(graph_path.into_owned()))?;
    let shader = serde_json::json!(material_key.as_str());
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/materials/{stem}.acaciadata");
    let material_path = project_dir.join(&relative_path);
    if material_path.exists() {
        return Err(EditorProjectError::AssetPathExists(material_path.display().to_string()).into());
    }
    if let Some(parent) = material_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let content = format!(
        "type = \"acacia.material.materialinstance\"\n\
         schema = 0\n\
         shader = {shader}\n\n\
         [surface]\n\
         alpha_mode = {{ kind = \"opaque\" }}\n\
         double_sided = false\n"
    );
    write_project_file_atomically(&material_path, content.as_bytes())?;
    let asset_id = match import_project_asset(service, state, &relative_path, false) {
        Ok(asset_id) => asset_id,
        Err(error) => {
            let _ = std::fs::remove_file(&material_path);
            return Err(error.into());
        }
    };
    state.report_info(format!("Created Shader Graph material {stem}."), "assets");
    Ok((relative_path, asset_id))
}

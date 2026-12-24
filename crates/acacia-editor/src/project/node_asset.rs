use acacia_asset::ProjectImportStore;
use acacia_core::Asset;
use acacia_import::ProjectImportService;
use acacia_node::{NodeAsset, NodeFile, to_toml_string, write_node_file};
use acacia_paths::project_relative::writable_project_relative_file;

use crate::state::{EditorState, Node};

use super::paths::{
    editor_asset_trash_file, is_node_asset_path, open_project_dir_from_state, parse_asset_id, parse_bool_field,
    resolve_asset_source_file, source_path_from_registry_path, write_project_file_atomically,
};
use super::{
    AssetFileMove, AssetFileRewrite, AssetFilesystemOperation, AssetLifecycleScan, EditorProjectError,
    ProjectImportOptions, asset_entries_from_store, begin_journaled_asset_write, canonicalize_node_file_script_fields,
    commit_project_asset_write, committed_generation, import_project_file, normalize_asset_stem,
    register_project_source_asset,
};

/// Edit one authoring field on a local node inside a Node asset source file.
/// The selected node comes from the Asset Structure panel; edits rewrite the
/// `.acacia` source in place and are journaled for undo/redo.
pub fn edit_node_asset_node_field_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    node_id: &str,
    field: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let entry = write
        .registry()
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(entry.path());
    if entry.type_name() != NodeAsset::TYPE_NAME || !is_node_asset_path(&source_path) {
        return Err(EditorProjectError::NotEditableNodeAsset(asset_id.to_string()));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableNodeAsset(asset_id.to_string()))?;

    let before_bytes = std::fs::read(&source_file)?;
    let content = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableNodeAsset(asset_id.to_string()))?;
    let mut node_file = acacia_node::parse_node_file(&content)?;
    canonicalize_node_file_script_fields(&project_dir, &mut node_file)?;
    let Some(index) = node_file.nodes.iter().position(|node| node.id.to_string() == node_id) else {
        return Err(EditorProjectError::NotEditableNodeAsset(node_id.to_string()));
    };

    let mut node = Node::from_node_data(node_file.nodes[index].clone());
    match field {
        "name" => {
            let name = value.trim();
            if name.is_empty() || name.chars().any(char::is_control) {
                return Err(EditorProjectError::InvalidNodeAssetFieldValue {
                    field: field.to_string(),
                    message: "name must be non-empty text".to_string(),
                });
            }
            node.name = name.to_string();
        }
        "active" => {
            node.active = parse_bool_field(value).ok_or_else(|| EditorProjectError::InvalidNodeAssetFieldValue {
                field: field.to_string(),
                message: "expected true or false".to_string(),
            })?;
        }
        "order" => {
            node.order = value
                .trim()
                .parse::<i32>()
                .map_err(|err| EditorProjectError::InvalidNodeAssetFieldValue {
                    field: field.to_string(),
                    message: err.to_string(),
                })?;
        }
        other => {
            return Err(EditorProjectError::UnknownNodeAssetField {
                field: other.to_string(),
            });
        }
    }
    node_file.nodes[index] = node.to_node_data()?;

    let after_bytes = to_toml_string(&node_file)?.into_bytes();
    let label = format!("Edit node asset {asset_id}.{node_id}.{field}");

    if after_bytes == before_bytes {
        return Ok(AssetFilesystemOperation {
            transaction_id: crate::EditorTransactionId::new(),
            label,
            project_dir,
            before_generation_sha256: before_generation_sha256.clone(),
            after_generation_sha256: before_generation_sha256,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    write_project_file_atomically(&source_file, &after_bytes)?;
    drop(write);
    let _ = import_project_file(service, &source_file, ProjectImportOptions::new(true));
    let store = ProjectImportStore::open(&project_dir)?;
    let after_generation_sha256 = committed_generation(&store)?;

    let transaction_id = state.record_asset_filesystem_edit(
        label.clone(),
        asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Edited Node asset node {node_id}.{field}."), "assets");

    Ok(AssetFilesystemOperation {
        transaction_id,
        label,
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: source_file.clone(),
            reimport_file: source_file,
            asset_id: id,
            before_bytes: Some(before_bytes),
            after_bytes,
        }],
    })
}

/// Write a node asset [`NodeFile`] to `assets/node-assets/<name>.acacia` and
/// reconcile it into the asset registry so the browser and `NodeAssets` can see
/// it, as one undo step. Returns the journal entry and the project-relative
/// path. The asset is loaded by path when instantiated, so it needs only the
/// file and a registry record, not an import-cache entry. The new file is
/// journaled as a move out of the editor trash, so undo moves it into the
/// trash and redo moves it back, the way a deleted asset is restored.
pub fn write_node_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
    node_asset: &NodeFile,
) -> Result<(AssetFilesystemOperation, String), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/node-assets/{stem}.acacia");
    let node_asset_path = project_dir.join(&relative_path);
    if node_asset_path.exists() {
        return Err(EditorProjectError::AssetPathExists(
            node_asset_path.display().to_string(),
        ));
    }
    let (mut write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    if let Some(parent) = node_asset_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut node_asset = node_asset.clone();
    canonicalize_node_file_script_fields(&project_dir, &mut node_asset)?;
    write_node_file(&node_asset_path, &node_asset)?;
    let registered = register_project_source_asset(service, write.registry_mut(), &relative_path, NodeAsset::TYPE_NAME)
        .and_then(|asset_id| Ok((asset_id, commit_project_asset_write(service, write)?)));
    let (asset_id, store) = match registered {
        Ok(registered) => registered,
        Err(error) => {
            std::fs::remove_file(&node_asset_path)?;
            return Err(error);
        }
    };
    let after_generation_sha256 = committed_generation(&store)?;
    let entry = store
        .registry()
        .lookup(asset_id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let trash_file = editor_asset_trash_file(&project_dir, entry);
    let label = format!("Create node asset {stem}");
    let transaction_id = state.record_asset_filesystem_edit(
        label.clone(),
        asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Created node asset {stem}."), "assets");
    let operation = AssetFilesystemOperation {
        transaction_id,
        label,
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves: vec![AssetFileMove {
            from: trash_file,
            to: node_asset_path,
        }],
        rewrites: Vec::new(),
    };
    Ok((operation, relative_path))
}

/// Write `node_asset` over the node asset at `relative_path` and reconcile it
/// into the asset registry, as one undo step labelled `label`: the journal
/// entry holds the bytes the file held and the ones it holds now. Returns
/// the journal entry and the normalized project-relative path.
pub fn write_existing_node_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    relative_path: &str,
    node_asset: &NodeFile,
    label: &str,
) -> Result<(AssetFilesystemOperation, String), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stripped = relative_path
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(relative_path)
        .trim_start_matches('/');
    let (normalized, node_asset_path) = writable_project_relative_file(&project_dir, stripped)?;
    let (mut write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let before_bytes = match std::fs::read(&node_asset_path) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    let mut node_asset = node_asset.clone();
    canonicalize_node_file_script_fields(&project_dir, &mut node_asset)?;
    let after_bytes = to_toml_string(&node_asset)?.into_bytes();
    write_project_file_atomically(&node_asset_path, &after_bytes)?;
    let registered = register_project_source_asset(service, write.registry_mut(), &normalized, NodeAsset::TYPE_NAME)
        .and_then(|asset_id| Ok((asset_id, commit_project_asset_write(service, write)?)));
    let (asset_id, store) = match registered {
        Ok(registered) => registered,
        Err(error) => {
            match &before_bytes {
                Some(bytes) => write_project_file_atomically(&node_asset_path, bytes)?,
                None => std::fs::remove_file(&node_asset_path)?,
            }
            return Err(error);
        }
    };
    let after_generation_sha256 = committed_generation(&store)?;
    let transaction_id = state.record_asset_filesystem_edit(
        label,
        asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Updated node asset {normalized}."), "assets");
    let operation = AssetFilesystemOperation {
        transaction_id,
        label: label.to_string(),
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves: Vec::new(),
        rewrites: vec![AssetFileRewrite {
            file: node_asset_path.clone(),
            reimport_file: node_asset_path,
            asset_id,
            before_bytes,
            after_bytes,
        }],
    };
    Ok((operation, normalized))
}

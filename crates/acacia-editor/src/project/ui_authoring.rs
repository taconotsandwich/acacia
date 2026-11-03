use crate::state::EditorState;
use crate::ui_document::html_spans::InsertPosition;
use acacia_asset::ProjectImportStore;
use acacia_import::ProjectImportService;

use super::paths::{
    is_ui_document_path, open_project_dir_from_state, parse_asset_id, resolve_asset_source_file,
    source_path_from_registry_path, write_project_file_atomically,
};
use super::{
    AssetFileRewrite, AssetFilesystemOperation, AssetLifecycleScan, EditorProjectError,
    ProjectImportOptions, asset_entries_from_store, begin_journaled_asset_write,
    committed_generation, import_project_file, load_asset_registry, normalize_asset_stem,
};

#[path = "ui_authoring/styles.rs"]
mod styles;

pub use styles::{
    edit_ui_document_stylesheet_field_journaled, set_ui_document_style_property_journaled,
};

/// Default markup for a freshly created UI document: a panel with a label and a
/// button, compiling clean against the authoring manifest. Every element
/// carries the editor's stable `data-acacia-id` so the Inspector can expose an
/// authoring hierarchy without deriving ids from order or tags.
const DEFAULT_UI_DOCUMENT: &str = "<html>\n  <head>\n    <style>\n      #panel-root { padding: 12px; }\n      #title { font-size: 18px; }\n    </style>\n  </head>\n  <body>\n    <panel data-acacia-id=\"panel-root\" id=\"panel-root\" class=\"root\">\n      <label data-acacia-id=\"title\" id=\"title\">New Document</label>\n      <button data-acacia-id=\"button\" id=\"button\">Click</button>\n    </panel>\n  </body>\n</html>\n";

/// Create a UI document asset at `assets/ui/<name>.html` from the default
/// template and reconcile it into the registry. Returns the project-relative
/// path. The runtime mounts the compiled document the importer writes; the
/// editor only needs the file plus a registry record.
pub fn create_ui_document_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
) -> Result<String, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/ui/{stem}.html");
    let document_path = project_dir.join(&relative_path);
    if document_path.exists() {
        return Err(EditorProjectError::AssetPathExists(
            document_path.display().to_string(),
        ));
    }
    if let Some(parent) = document_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&document_path, DEFAULT_UI_DOCUMENT)?;
    state.set_assets(load_asset_registry(service, &project_dir)?);
    state.report_info(format!("Created UI document {stem}."), "assets");
    Ok(relative_path)
}

/// Edit one field of a stable UI document element and journal the file rewrite
/// for undo/redo. The element is identified only by `data-acacia-id`; missing ids
/// or duplicate ids are hard errors rather than compatibility fallbacks.
pub fn edit_ui_document_element_field_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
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
    if !is_ui_document_path(&source_path) {
        return Err(EditorProjectError::NotEditableUiDocument(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;

    let before_bytes = std::fs::read(&source_file)?;
    let markup = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;
    let after_markup = crate::ui_document::edit_ui_element_field(
        Some(&source_file),
        &markup,
        element_id,
        field,
        value,
    )?;
    let after_bytes = after_markup.into_bytes();
    let label = format!("Edit UI document {asset_id}.{element_id}.{field}");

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
    state.report_info(format!("Edited UI element {element_id}.{field}."), "ui");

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

/// Insert one authored UI element template into a UIDocument source file and
/// journal the rewrite for undo/redo. `parent_element_id == ""` inserts under
/// the document body; otherwise the parent is resolved by required
/// `data-acacia-id`.
pub fn insert_ui_document_element_template_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    parent_element_id: &str,
    template_key: &str,
) -> Result<(AssetFilesystemOperation, String), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let entry = write
        .registry()
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(entry.path());
    if !is_ui_document_path(&source_path) {
        return Err(EditorProjectError::NotEditableUiDocument(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;

    let before_bytes = std::fs::read(&source_file)?;
    let markup = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;
    let (after_markup, inserted_id) = crate::ui_document::insert_ui_element_template(
        Some(&source_file),
        &markup,
        parent_element_id,
        template_key,
    )?;
    let after_bytes = after_markup.into_bytes();
    let label = format!("Insert UI document {asset_id}.{inserted_id}");

    if after_bytes == before_bytes {
        return Ok((
            AssetFilesystemOperation {
                transaction_id: crate::EditorTransactionId::new(),
                label,
                project_dir,
                before_generation_sha256: before_generation_sha256.clone(),
                after_generation_sha256: before_generation_sha256,
                moves: Vec::new(),
                rewrites: Vec::new(),
            },
            inserted_id,
        ));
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
    state.report_info(format!("Inserted UI element {inserted_id}."), "ui");

    Ok((
        AssetFilesystemOperation {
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
        },
        inserted_id,
    ))
}

/// Move a UIDocument element before/after/into a target element and journal the
/// rewrite for undo/redo. Moving an element into its own subtree is rejected and
/// leaves the file untouched.
pub fn move_ui_document_element_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
    target_id: &str,
    position: InsertPosition,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let label = format!("Move UI document {asset_id}.{element_id}");
    let report = format!("Moved UI element {element_id}.");
    rewrite_ui_document_element_journaled(
        service,
        state,
        asset_id,
        label,
        report,
        |path, markup| {
            Ok(crate::ui_document::move_ui_element(
                Some(path),
                markup,
                element_id,
                target_id,
                position,
            )?)
        },
    )
}

/// Delete a UIDocument element (and its subtree) and journal the rewrite for
/// undo/redo.
pub fn delete_ui_document_element_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let label = format!("Delete UI document {asset_id}.{element_id}");
    let report = format!("Deleted UI element {element_id}.");
    rewrite_ui_document_element_journaled(
        service,
        state,
        asset_id,
        label,
        report,
        |path, markup| {
            Ok(crate::ui_document::delete_ui_element(
                Some(path),
                markup,
                element_id,
            )?)
        },
    )
}

/// Duplicate a UIDocument element as its following sibling — with fresh
/// `data-acacia-id`s on the copied subtree — and journal the rewrite for
/// undo/redo. Returns the operation and the copied root's new id so the caller
/// can select the copy.
pub fn duplicate_ui_document_element_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
) -> Result<(AssetFilesystemOperation, String), EditorProjectError> {
    let label = format!("Duplicate UI document {asset_id}.{element_id}");
    let report = format!("Duplicated UI element {element_id}.");
    let mut new_root_id = String::new();
    let operation = rewrite_ui_document_element_journaled(
        service,
        state,
        asset_id,
        label,
        report,
        |path, markup| {
            let (after, id) =
                crate::ui_document::duplicate_ui_element(Some(path), markup, element_id)?;
            new_root_id = id;
            Ok(after)
        },
    )?;
    Ok((operation, new_root_id))
}

/// Set (or, for an empty value, remove) the author-facing HTML `id` attribute of
/// a UIDocument element and journal the rewrite for undo/redo. This never
/// touches the immutable `data-acacia-id` identity key.
pub fn rename_ui_document_element_id_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
    new_html_id: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let label = format!("Rename UI document {asset_id}.{element_id} id");
    let report = format!("Renamed UI element {element_id} id.");
    rewrite_ui_document_element_journaled(
        service,
        state,
        asset_id,
        label,
        report,
        |path, markup| {
            Ok(crate::ui_document::rename_ui_element_html_id(
                Some(path),
                markup,
                element_id,
                new_html_id,
            )?)
        },
    )
}

/// Shared journaled-rewrite core for single-file UIDocument element operations
/// (move/delete/duplicate/rename). Resolves the asset to its source file, applies
/// `edit` to the current markup, and — when the bytes change — writes atomically,
/// reimports, and records the rewrite under `label` for byte-exact undo/redo,
/// exactly like the other UI-authoring edits. An `edit` that returns unchanged
/// markup yields an effect-free operation.
fn rewrite_ui_document_element_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    label: String,
    report: String,
    edit: impl FnOnce(&std::path::Path, &str) -> Result<String, EditorProjectError>,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let entry = write
        .registry()
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(entry.path());
    if !is_ui_document_path(&source_path) {
        return Err(EditorProjectError::NotEditableUiDocument(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;

    let before_bytes = std::fs::read(&source_file)?;
    let markup = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;
    let after_bytes = edit(&source_file, &markup)?.into_bytes();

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
    state.report_info(report, "ui");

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

/// Add a `data-acacia-id` attribute to each authored element of a UIDocument
/// source file that lacks one, and journal the rewrite for undo/redo. Imported
/// HTML carries no authoring ids, so this prepares it for editing; the parser
/// and editor paths stay strict about ids.
pub fn prepare_ui_document_authoring_ids_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
) -> Result<(AssetFilesystemOperation, usize), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    let id = parse_asset_id(asset_id)?;
    let entry = write
        .registry()
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;

    let source_path = source_path_from_registry_path(entry.path());
    if !is_ui_document_path(&source_path) {
        return Err(EditorProjectError::NotEditableUiDocument(
            asset_id.to_string(),
        ));
    }
    let source_file = resolve_asset_source_file(&project_dir, &source_path)?
        .ok_or_else(|| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;

    let before_bytes = std::fs::read(&source_file)?;
    let markup = String::from_utf8(before_bytes.clone())
        .map_err(|_| EditorProjectError::NotEditableUiDocument(asset_id.to_string()))?;
    let (after_markup, inserted_count) =
        crate::ui_document::add_missing_authoring_ids(Some(&source_file), &markup)?;
    let after_bytes = after_markup.into_bytes();
    let label = format!("Prepare UI document {asset_id} authoring ids");

    if after_bytes == before_bytes {
        return Ok((
            AssetFilesystemOperation {
                transaction_id: crate::EditorTransactionId::new(),
                label,
                project_dir,
                before_generation_sha256: before_generation_sha256.clone(),
                after_generation_sha256: before_generation_sha256,
                moves: Vec::new(),
                rewrites: Vec::new(),
            },
            inserted_count,
        ));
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
    state.report_info(format!("Added {inserted_count} UI authoring ids."), "ui");

    Ok((
        AssetFilesystemOperation {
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
        },
        inserted_count,
    ))
}

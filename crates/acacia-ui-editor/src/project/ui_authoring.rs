use crate::project::UiAuthoringError;
use crate::ui_document::html_spans::InsertPosition;
use acacia_editor::project::asset_document::sources::{AssetSourceDescription, AssetSourceRewrite};
use acacia_editor::project::{
    AssetFilesystemOperation, EditorProjectError, load_asset_registry, normalize_asset_stem,
    open_project_dir_from_state,
};
use acacia_editor::state::EditorState;
use acacia_import::ProjectImportService;

#[path = "ui_authoring/styles.rs"]
mod styles;
pub use styles::{
    edit_ui_document_stylesheet_field_journaled, set_ui_document_style_property_journaled,
};

const DEFAULT_UI_DOCUMENT: &str = "<html>\n  <head>\n    <style>\n      #panel-root { padding: 12px; }\n      #title { font-size: 18px; }\n    </style>\n  </head>\n  <body>\n    <panel data-acacia-id=\"panel-root\" id=\"panel-root\" class=\"root\">\n      <label data-acacia-id=\"title\" id=\"title\">New Document</label>\n      <button data-acacia-id=\"button\" id=\"button\">Click</button>\n    </panel>\n  </body>\n</html>\n";

pub fn create_ui_document_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
) -> Result<String, UiAuthoringError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/ui/{stem}.html");
    let document_path = project_dir.join(&relative_path);
    if document_path.exists() {
        return Err(
            EditorProjectError::AssetPathExists(document_path.display().to_string()).into(),
        );
    }
    if let Some(parent) = document_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&document_path, DEFAULT_UI_DOCUMENT)?;
    state.set_assets(load_asset_registry(service, &project_dir)?);
    state.report_info(format!("Created UI document {stem}."), "assets");
    Ok(relative_path)
}

pub(super) fn rewrite_document<T>(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    describe: impl FnOnce(&T) -> AssetSourceDescription,
    edit: impl FnOnce(&std::path::Path, &str) -> Result<(String, T), UiAuthoringError>,
) -> Result<(AssetFilesystemOperation, T), UiAuthoringError> {
    crate::project::open_source(state, asset_id, UiAuthoringError::NotEditableUiDocument)?
        .rewrite_sources(service, state, "ui", describe, |_, file| {
            if file.extension().and_then(|extension| extension.to_str()) != Some("html") {
                return Err(UiAuthoringError::NotEditableUiDocument(asset_id.into()));
            }
            let before_bytes = std::fs::read(file)?;
            let markup = std::str::from_utf8(&before_bytes)
                .map_err(|_| UiAuthoringError::NotEditableUiDocument(asset_id.into()))?;
            let (after, result) = edit(file, markup)?;
            Ok((
                vec![AssetSourceRewrite {
                    file: file.to_path_buf(),
                    before_bytes,
                    after_bytes: after.into_bytes(),
                }],
                result,
            ))
        })
}

pub fn edit_ui_document_element_field_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
    field: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, UiAuthoringError> {
    let (operation, ()) = rewrite_document(
        service,
        state,
        asset_id,
        |_: &()| AssetSourceDescription {
            label: format!("Edit UI document {asset_id}.{element_id}.{field}"),
            report: format!("Edited UI element {element_id}.{field}."),
        },
        |file, markup| {
            Ok((
                crate::ui_document::edit_ui_element_field(
                    Some(file),
                    markup,
                    element_id,
                    field,
                    value,
                )?,
                (),
            ))
        },
    )?;
    Ok(operation)
}
pub fn insert_ui_document_element_template_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    parent_element_id: &str,
    template_key: &str,
) -> Result<(AssetFilesystemOperation, String), UiAuthoringError> {
    rewrite_document(
        service,
        state,
        asset_id,
        |id: &String| AssetSourceDescription {
            label: format!("Insert UI document {asset_id}.{id}"),
            report: format!("Inserted UI element {id}."),
        },
        |file, markup| {
            Ok(crate::ui_document::insert_ui_element_template(
                Some(file),
                markup,
                parent_element_id,
                template_key,
            )?)
        },
    )
}
pub fn move_ui_document_element_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
    target_id: &str,
    position: InsertPosition,
) -> Result<AssetFilesystemOperation, UiAuthoringError> {
    let (operation, ()) = rewrite_document(
        service,
        state,
        asset_id,
        |_: &()| AssetSourceDescription {
            label: format!("Move UI document {asset_id}.{element_id}"),
            report: format!("Moved UI element {element_id}."),
        },
        |file, markup| {
            Ok((
                crate::ui_document::move_ui_element(
                    Some(file),
                    markup,
                    element_id,
                    target_id,
                    position,
                )?,
                (),
            ))
        },
    )?;
    Ok(operation)
}
pub fn delete_ui_document_element_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
) -> Result<AssetFilesystemOperation, UiAuthoringError> {
    let (operation, ()) = rewrite_document(
        service,
        state,
        asset_id,
        |_: &()| AssetSourceDescription {
            label: format!("Delete UI document {asset_id}.{element_id}"),
            report: format!("Deleted UI element {element_id}."),
        },
        |file, markup| {
            Ok((
                crate::ui_document::delete_ui_element(Some(file), markup, element_id)?,
                (),
            ))
        },
    )?;
    Ok(operation)
}
pub fn duplicate_ui_document_element_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
) -> Result<(AssetFilesystemOperation, String), UiAuthoringError> {
    rewrite_document(
        service,
        state,
        asset_id,
        |_: &String| AssetSourceDescription {
            label: format!("Duplicate UI document {asset_id}.{element_id}"),
            report: format!("Duplicated UI element {element_id}."),
        },
        |file, markup| {
            Ok(crate::ui_document::duplicate_ui_element(
                Some(file),
                markup,
                element_id,
            )?)
        },
    )
}
pub fn rename_ui_document_element_id_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    element_id: &str,
    new_html_id: &str,
) -> Result<AssetFilesystemOperation, UiAuthoringError> {
    let (operation, ()) = rewrite_document(
        service,
        state,
        asset_id,
        |_: &()| AssetSourceDescription {
            label: format!("Rename UI document {asset_id}.{element_id} id"),
            report: format!("Renamed UI element {element_id} id."),
        },
        |file, markup| {
            Ok((
                crate::ui_document::rename_ui_element_html_id(
                    Some(file),
                    markup,
                    element_id,
                    new_html_id,
                )?,
                (),
            ))
        },
    )?;
    Ok(operation)
}
pub fn prepare_ui_document_authoring_ids_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
) -> Result<(AssetFilesystemOperation, usize), UiAuthoringError> {
    rewrite_document(
        service,
        state,
        asset_id,
        |count: &usize| AssetSourceDescription {
            label: format!("Prepare UI document {asset_id} authoring ids"),
            report: format!("Added {count} UI authoring ids."),
        },
        |file, markup| {
            Ok(crate::ui_document::add_missing_authoring_ids(
                Some(file),
                markup,
            )?)
        },
    )
}

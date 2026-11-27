use crate::project::UiAuthoringError;
use acacia_editor::project::AssetFilesystemOperation;
use acacia_editor::project::asset_document::sources::{AssetSourceDescription, AssetSourceRewrite};
use acacia_editor::state::EditorState;
use acacia_import::ProjectImportService;

pub fn edit_css_stylesheet_field_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    field: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, UiAuthoringError> {
    let (operation, ()) =
        crate::project::open_source(state, asset_id, UiAuthoringError::NotEditableCssStylesheet)?
            .rewrite_sources::<_, UiAuthoringError>(
            service,
            state,
            "assets",
            |_: &()| AssetSourceDescription {
                label: format!("Edit CSS stylesheet {asset_id}.{field}"),
                report: format!("Edited CSS stylesheet {asset_id}.{field}."),
            },
            |_, file| {
                if crate::authoring_source::css_stylesheet_source_path(&file.to_string_lossy())
                    .is_none()
                {
                    return Err(UiAuthoringError::NotEditableCssStylesheet(asset_id.into()));
                }
                let before_bytes = std::fs::read(file)?;
                let css = std::str::from_utf8(&before_bytes)
                    .map_err(|_| UiAuthoringError::NotEditableCssStylesheet(asset_id.into()))?;
                let after_bytes =
                    crate::ui_document::edit_stylesheet_field(css, field, value)?.into_bytes();
                Ok((
                    vec![AssetSourceRewrite {
                        file: file.to_path_buf(),
                        before_bytes,
                        after_bytes,
                    }],
                    (),
                ))
            },
        )?;
    Ok(operation)
}

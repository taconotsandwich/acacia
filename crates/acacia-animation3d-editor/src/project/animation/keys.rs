//! Key edits on an authored 3D clip's lanes, through the same curve edits a
//! timeline clip takes. The importer refuses a curve with no keys, so a lane
//! keeps its last one.

use acacia_import::ProjectImportService;
use toml_edit::{DocumentMut, Item};

use super::{ANIMATION_CLIP_3D_DATA_TYPE, edit_animation_clip_document_journaled};
use acacia_editor::project::{
    AssetFilesystemOperation, CurveKeyEdit, CurveRules, CurveValueKind, EditorProjectError,
    apply_key_edit,
};
use acacia_editor::state::EditorState;

fn invalid(message: impl Into<String>) -> EditorProjectError {
    EditorProjectError::InvalidAnimationClipEdit(message.into())
}

/// The value a lane holds, by the field its curve is stored under.
fn lane_kind(curve_path: &str) -> Option<CurveValueKind> {
    match curve_path.rsplit('.').next()? {
        "translations" | "scales" => Some(CurveValueKind::Vector(3)),
        "rotations" => Some(CurveValueKind::Vector(4)),
        "weights" => Some(CurveValueKind::Float),
        _ => None,
    }
}

/// The item at a lane's `tracks[0].translations` style of path.
fn item_at<'a>(document: &'a mut DocumentMut, path: &str) -> Option<&'a mut Item> {
    let mut item = document.as_item_mut();
    for segment in path.split('.') {
        let (name, index) = match segment.split_once('[') {
            Some((name, index)) => (name, Some(index.strip_suffix(']')?.parse::<usize>().ok()?)),
            None => (segment, None),
        };
        item = item.get_mut(name)?;
        if let Some(index) = index {
            item = item.get_mut(index)?;
        }
    }
    Some(item)
}

/// Apply `edit` to the curve at `curve_path`. Returns the index, among that
/// curve's keys in time order, of the key the edit left selected.
pub(crate) fn animation_clip3d_edit_key(
    service: &ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    curve_path: &str,
    edit: &CurveKeyEdit,
) -> Result<(AssetFilesystemOperation, usize), EditorProjectError> {
    let kind = lane_kind(curve_path)
        .ok_or_else(|| invalid(format!("'{curve_path}' is not a keyed curve of this clip.")))?;
    let mut selected = 0;
    let operation = edit_animation_clip_document_journaled(
        service,
        state,
        asset_id,
        ANIMATION_CLIP_3D_DATA_TYPE,
        format!("Edit animation clip {asset_id}.{curve_path}"),
        true,
        |document| {
            let limit = document
                .get("duration")
                .and_then(|duration| {
                    let duration = duration.as_value()?;
                    duration
                        .as_float()
                        .or_else(|| duration.as_integer().map(|duration| duration as f64))
                })
                .unwrap_or(0.0);
            let curve = item_at(document, curve_path)
                .and_then(Item::as_table_like_mut)
                .ok_or_else(|| invalid(format!("This clip has no curve at '{curve_path}'.")))?;
            let rules = CurveRules {
                kind: Some(kind),
                limit,
                minimum: 1,
            };
            selected = apply_key_edit(curve, &rules, edit).map_err(invalid)?;
            Ok(())
        },
    )?;
    Ok((operation, selected))
}

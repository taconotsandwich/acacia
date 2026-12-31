//! Viewport gestures for 2D `SpriteRenderer` handles: custom pivot and
//! `Sliced`/`Tiled` outer size drags, committed as a single undoable edit on
//! [`EditorSession`].

use acacia_editor::package::ViewportGestureProvider;
use acacia_editor::session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use serde_json::Value as Json;
#[cfg(feature = "world-view")]
use serde_json::json;

pub(crate) const PACKAGE: &str = "acacia-rendering2d";

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SpriteGesture {
    /// Override a `SpriteRenderer`'s normalized pivot (`UseAssetPivot = false`,
    /// `PivotX`, `PivotY`).
    SetPivot { node_id: String, pivot: [f32; 2] },
    /// Update a `Sliced`/`Tiled` `SpriteRenderer`'s world dimensions (`SizeX`,
    /// `SizeY`).
    SetSize { node_id: String, size: [f32; 2] },
}

impl SpriteGesture {
    #[cfg(feature = "world-view")]
    pub(crate) fn to_json(&self) -> Json {
        match self {
            Self::SetPivot { node_id, pivot } => json!({
                "gesture": "sprite_pivot",
                "node_id": node_id,
                "pivot": [pivot[0], pivot[1]],
            }),
            Self::SetSize { node_id, size } => json!({
                "gesture": "sprite_size",
                "node_id": node_id,
                "size": [size[0], size[1]],
            }),
        }
    }

    pub(crate) fn from_json(payload: &Json) -> Option<Self> {
        let node_id = payload.get("node_id")?.as_str()?.to_owned();
        let pair = |key: &str| -> Option<[f32; 2]> {
            let arr = payload.get(key)?.as_array()?;
            if arr.len() != 2 {
                return None;
            }
            let x = arr[0].as_f64()? as f32;
            let y = arr[1].as_f64()? as f32;
            (x.is_finite() && y.is_finite()).then_some([x, y])
        };
        match payload.get("gesture")?.as_str()? {
            "sprite_pivot" => Some(Self::SetPivot {
                node_id,
                pivot: pair("pivot")?,
            }),
            "sprite_size" => Some(Self::SetSize {
                node_id,
                size: pair("size")?,
            }),
            _ => None,
        }
    }
}

/// Apply one `SpriteRenderer` handle gesture to `session` in a single undo
/// operation scope.
pub(crate) fn apply(session: &mut EditorSession, payload: &Json) -> EditorCommandResult {
    let Some(gesture) = SpriteGesture::from_json(payload) else {
        return rejected("The viewport sent a 2D sprite gesture the editor does not know.");
    };
    let node_id = match &gesture {
        SpriteGesture::SetPivot { node_id, .. } | SpriteGesture::SetSize { node_id, .. } => node_id,
    };
    let has_renderer = session
        .snapshot()
        .nodes
        .iter()
        .any(|node| node.id == *node_id && node.components.contains_key("SpriteRenderer"));
    if !has_renderer {
        return rejected("The target node no longer holds a SpriteRenderer.");
    }
    match gesture {
        SpriteGesture::SetPivot { node_id, pivot } => {
            if !(0.0..=1.0).contains(&pivot[0]) || !(0.0..=1.0).contains(&pivot[1]) {
                return rejected("SpriteRenderer pivot components must stay within 0..=1.");
            }
            let px = format!("{:.5}", pivot[0]);
            let py = format!("{:.5}", pivot[1]);
            commit_fields(
                session,
                "Edit SpriteRenderer pivot",
                &node_id,
                &[("UseAssetPivot", "false"), ("PivotX", &px), ("PivotY", &py)],
            )
        }
        SpriteGesture::SetSize { node_id, size } => {
            if size[0] < 0.0 || size[1] < 0.0 {
                return rejected("SpriteRenderer size components must be non-negative.");
            }
            let sx = format!("{:.5}", size[0]);
            let sy = format!("{:.5}", size[1]);
            commit_fields(
                session,
                "Edit SpriteRenderer size",
                &node_id,
                &[("SizeX", &sx), ("SizeY", &sy)],
            )
        }
    }
}

fn commit_fields(
    session: &mut EditorSession,
    label: &str,
    node_id: &str,
    fields: &[(&str, &str)],
) -> EditorCommandResult {
    let scope = session.begin_operation_scope(label);
    let mut failure = None;
    for &(field, value) in fields {
        let result = session.set_node_component_field(node_id, "SpriteRenderer", field, value);
        if !result.is_success() {
            failure = Some(result);
            break;
        }
    }
    let ended = session.end_operation_scope(scope);
    debug_assert!(ended.is_success());
    if let Some(err) = failure {
        return err;
    }
    EditorCommandResult::succeeded(
        format!("{label}."),
        "viewport",
        vec![
            EditorRefreshHint::World,
            EditorRefreshHint::Inspector,
            EditorRefreshHint::Console,
            EditorRefreshHint::History,
        ],
    )
}

fn rejected(message: &str) -> EditorCommandResult {
    EditorCommandResult::failed(
        message,
        "viewport",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Inspector],
    )
}

const SPRITE_GESTURES: ViewportGestureProvider = ViewportGestureProvider {
    package: PACKAGE,
    apply,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(SPRITE_GESTURES);
}

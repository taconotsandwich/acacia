//! The gestures the viewport finishes on a motion path, as the payload an
//! extension hands the session: selecting a key's clip in the Timeline and
//! moving a key's value.

use acacia_core::{Vector2, Vector3};
use acacia_editor::session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use acacia_value::Value;
use serde_json::{Value as Json, json};

use crate::session::TweenEditing;

#[derive(Clone, Debug, PartialEq)]
pub enum MotionGesture {
    /// Select the clip `clip` of track `track` in the Timeline.
    SelectKey {
        revision: String,
        track: String,
        clip: String,
    },
    /// Set the end value of clip `node` of tween `asset_id`; 2 or 3
    /// components.
    MoveKey {
        revision: String,
        asset_id: String,
        node: usize,
        value: Vec<f32>,
    },
}

impl MotionGesture {
    pub fn to_json(&self) -> Json {
        match self {
            Self::SelectKey { revision, track, clip } => {
                json!({"gesture": "select_key", "revision": revision, "track": track, "clip": clip})
            }
            Self::MoveKey {
                revision,
                asset_id,
                node,
                value,
            } => json!({
                "gesture": "move_key",
                "revision": revision,
                "asset_id": asset_id,
                "node": node,
                "value": value,
            }),
        }
    }

    pub fn from_json(payload: &Json) -> Option<Self> {
        let text = |key: &str| payload.get(key)?.as_str().map(str::to_owned);
        match payload.get("gesture")?.as_str()? {
            "select_key" => Some(Self::SelectKey {
                revision: text("revision")?,
                track: text("track")?,
                clip: text("clip")?,
            }),
            "move_key" => Some(Self::MoveKey {
                revision: text("revision")?,
                asset_id: text("asset_id")?,
                node: usize::try_from(payload.get("node")?.as_u64()?).ok()?,
                value: payload
                    .get("value")?
                    .as_array()?
                    .iter()
                    .map(|component| component.as_f64().map(|component| component as f32))
                    .collect::<Option<_>>()?,
            }),
            _ => None,
        }
    }
}

/// Apply the gesture `payload` to the session's open tween. A gesture made
/// on a tween that has since changed fails instead of editing another one.
pub fn apply(session: &mut EditorSession, payload: &Json) -> EditorCommandResult {
    let Some(gesture) = MotionGesture::from_json(payload) else {
        return rejected("The viewport sent a tween gesture the editor does not know.");
    };
    let snapshot = session.snapshot();
    let revision = match &gesture {
        MotionGesture::SelectKey { revision, .. } | MotionGesture::MoveKey { revision, .. } => revision,
    };
    if !snapshot
        .timeline_panel
        .as_ref()
        .is_some_and(|view| view.is_tween && view.revision == *revision)
    {
        return rejected("The tween changed. Use the refreshed viewport.");
    }
    match gesture {
        MotionGesture::SelectKey { track, clip, .. } => {
            session.timeline_view().select(&snapshot, &track, &clip);
            session.publish_snapshot();
            EditorCommandResult::no_op(String::new(), "tween", vec![EditorRefreshHint::Inspector])
        }
        MotionGesture::MoveKey {
            asset_id, node, value, ..
        } => {
            let value = match value[..] {
                [x, y] => Value::Vec2(Vector2::new(x, y)),
                [x, y, z] => Value::Vec3(Vector3::new(x, y, z)),
                _ => return rejected("A key holds a 2D or 3D position."),
            };
            let value = serde_json::to_value(value).expect("a vector serializes");
            session.tween_set_field(&asset_id, node, "/to", value)
        }
    }
}

fn rejected(message: &str) -> EditorCommandResult {
    EditorCommandResult::failed(
        message,
        "tween",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Assets, EditorRefreshHint::Inspector],
    )
}

#[cfg(test)]
#[path = "../tests/motion_paths/gesture.rs"]
mod tests;

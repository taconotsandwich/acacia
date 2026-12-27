//! `ViewportGestureProvider` for `acacia-animation2d` committing stroke-coalesced
//! World View bone-setup, weight-brush, and FFD drags as single undo entries.

use acacia_editor::package::ViewportGestureProvider;
use acacia_editor::session::{EditorCommandErrorKind, EditorCommandResult, EditorRefreshHint, EditorSession};
use glam::Vec2;
use serde_json::Value as Json;

use super::{
    BoneSetupPatch2D, WeightStrokeDab2D, apply_ffd_vertex_stroke_to_clip_2d, paint_skin_2d_weight_stroke,
    set_skeleton_2d_bone_setup,
};

pub const PACKAGE: &str = "acacia-animation2d";

fn rejected(message: impl Into<String>) -> EditorCommandResult {
    EditorCommandResult::failed(
        message.into(),
        "viewport",
        EditorCommandErrorKind::Validation,
        vec![EditorRefreshHint::Inspector],
    )
}

fn parse_vec2(payload: &Json, key: &str) -> Option<[f32; 2]> {
    let arr = payload.get(key)?.as_array()?;
    if arr.len() != 2 {
        return None;
    }
    let x = arr[0].as_f64()? as f32;
    let y = arr[1].as_f64()? as f32;
    (x.is_finite() && y.is_finite()).then_some([x, y])
}

pub fn apply_viewport_gesture(session: &mut EditorSession, payload: &Json) -> EditorCommandResult {
    let Some(kind) = payload.get("gesture").and_then(Json::as_str) else {
        return rejected("The viewport sent a 2D skeletal gesture without a gesture kind.");
    };
    match kind {
        "set_bone_setup_position" => {
            let Some(asset_id) = payload.get("skeleton_asset_id").and_then(Json::as_str) else {
                return rejected("Missing skeleton_asset_id in bone gesture.");
            };
            let Some(bone_index) = payload
                .get("bone_index")
                .and_then(Json::as_u64)
                .and_then(|v| u16::try_from(v).ok())
            else {
                return rejected("Invalid bone_index in bone gesture.");
            };
            let Some(position) = parse_vec2(payload, "position") else {
                return rejected("Invalid finite position in bone gesture.");
            };
            let patch = BoneSetupPatch2D {
                position: Some(position),
                ..BoneSetupPatch2D::default()
            };
            set_skeleton_2d_bone_setup(session, asset_id, bone_index, &patch)
        }
        "paint_weight_stroke" => {
            let Some(asset_id) = payload.get("skin_asset_id").and_then(Json::as_str) else {
                return rejected("Missing skin_asset_id in weight stroke gesture.");
            };
            let Some(slot) = payload
                .get("slot")
                .and_then(Json::as_u64)
                .and_then(|v| u16::try_from(v).ok())
            else {
                return rejected("Invalid slot in weight stroke gesture.");
            };
            let Some(attachment) = payload.get("attachment").and_then(Json::as_str) else {
                return rejected("Missing attachment in weight stroke gesture.");
            };
            let Some(bone_index) = payload
                .get("bone_index")
                .and_then(Json::as_u64)
                .and_then(|v| u16::try_from(v).ok())
            else {
                return rejected("Invalid bone_index in weight stroke gesture.");
            };
            let Some(samples_val) = payload.get("samples") else {
                return rejected("Missing samples in weight stroke gesture.");
            };
            let dabs = match WeightStrokeDab2D::parse_list(samples_val) {
                Ok(d) => d,
                Err(msg) => return rejected(msg),
            };
            paint_skin_2d_weight_stroke(session, asset_id, slot, attachment, bone_index, &dabs)
        }
        "ffd_vertex_stroke" => {
            let Some(clip_asset_id) = payload.get("clip_asset_id").and_then(Json::as_str) else {
                return rejected("Missing clip_asset_id in FFD vertex gesture.");
            };
            let Some(slot) = payload
                .get("slot")
                .and_then(Json::as_u64)
                .and_then(|v| u16::try_from(v).ok())
            else {
                return rejected("Invalid slot in FFD vertex gesture.");
            };
            let Some(attachment) = payload.get("attachment").and_then(Json::as_str) else {
                return rejected("Missing attachment in FFD vertex gesture.");
            };
            let Some(key_time) = payload.get("key_time").and_then(Json::as_f64).map(|t| t as f32) else {
                return rejected("Invalid key_time in FFD vertex gesture.");
            };
            let Some(vertex_index) = payload
                .get("vertex_index")
                .and_then(Json::as_u64)
                .and_then(|v| u16::try_from(v).ok())
            else {
                return rejected("Invalid vertex_index in FFD vertex gesture.");
            };
            let Some([dx, dy]) = parse_vec2(payload, "delta") else {
                return rejected("Invalid delta in FFD vertex gesture.");
            };
            apply_ffd_vertex_stroke_to_clip_2d(
                session,
                clip_asset_id,
                slot,
                attachment,
                key_time,
                vertex_index,
                Vec2::new(dx, dy),
            )
        }
        other => rejected(format!("Unknown 2D skeletal viewport gesture '{other}'.")),
    }
}

const SKELETON_GESTURES_2D: ViewportGestureProvider = ViewportGestureProvider {
    package: PACKAGE,
    apply: apply_viewport_gesture,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(SKELETON_GESTURES_2D);
}

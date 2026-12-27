//! Undoable 2D skeletal keyframe curve authoring (`Linear`, `Stepped`, single-
//! and multi-channel `[cx1, cy1, cx2, cy2]` Bezier tangents) and isolated
//! side-effect-free [`SkeletalClipPreview2D`] pose/FFD scrubbing.

use std::sync::Arc;

use acacia_animation_core::LoopMode;
use acacia_animation2d::skeleton::{Skeleton2D, SkeletonConstraintState2D, SkeletonPose2D, Skin2D};
use acacia_animation2d::tracks::{
    AnimationClip2D, DeformState2D, TrackMixer2D, TrackMixerApplyContext2D, TrackPlayOptions2D,
    validate_bezier_handles_2d,
};
use acacia_core::AssetId;
use acacia_editor::project::EditorProjectError;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use glam::Vec2;
use toml_edit::{Array, DocumentMut, Item, Value};

use super::{ANIMATION_CLIP_2D_TYPE, commit_authoring_operation, invalid_edit, rewrite_toml_asset_journaled};

/// Curve shape written onto `timelines[timeline_index].keys[key_index].curve`
/// of an `acacia.animation2d.animationclip2d` document.
#[derive(Clone, Debug, PartialEq)]
pub enum AuthoredKeyCurve2D {
    Linear,
    Stepped,
    SingleBezier([f32; 4]),
    MultiBezier(Vec<[f32; 4]>),
}

impl AuthoredKeyCurve2D {
    pub fn from_json(value: &serde_json::Value) -> Result<Self, String> {
        if let Some(name) = value.as_str() {
            return match name.to_ascii_lowercase().as_str() {
                "linear" => Ok(Self::Linear),
                "stepped" => Ok(Self::Stepped),
                other => Err(format!(
                    "Unknown 2D curve mode '{other}' (expected linear, stepped, or Bezier array)."
                )),
            };
        }
        let Some(arr) = value.as_array() else {
            return Err(
                "Expected 'curve' as \"linear\", \"stepped\", [cx1, cy1, cx2, cy2], or list of 4-tuples.".into(),
            );
        };
        if arr.len() == 4 && arr.iter().all(serde_json::Value::is_number) {
            let h = parse_handle_4(arr)?;
            return Ok(Self::SingleBezier(h));
        }
        if arr.is_empty() {
            return Err("Multi-channel Bezier 'curve' array must not be empty.".into());
        }
        let mut multi = Vec::with_capacity(arr.len());
        for item in arr {
            let Some(inner) = item.as_array() else {
                return Err("Expected each multi-channel Bezier entry to be [cx1, cy1, cx2, cy2].".into());
            };
            multi.push(parse_handle_4(inner)?);
        }
        Ok(Self::MultiBezier(multi))
    }
}

fn parse_handle_4(arr: &[serde_json::Value]) -> Result<[f32; 4], String> {
    if arr.len() != 4 {
        return Err("Bezier handle array must contain 4 numbers [cx1, cy1, cx2, cy2].".into());
    }
    let mut out = [0.0_f32; 4];
    for (idx, item) in arr.iter().enumerate() {
        let num = item
            .as_f64()
            .ok_or_else(|| "Bezier handle coordinates must be finite numbers.".to_string())? as f32;
        if !num.is_finite() {
            return Err("Bezier handle coordinates must be finite numbers.".into());
        }
        out[idx] = num;
    }
    Ok(out)
}

fn read_toml_time(item: Option<&Item>) -> Option<f32> {
    let val = item?;
    let t = val.as_float().or_else(|| val.as_integer().map(|v| v as f64))? as f32;
    t.is_finite().then_some(t)
}

fn handle_to_toml_array([cx1, cy1, cx2, cy2]: [f32; 4]) -> Value {
    let mut arr = Array::new();
    arr.push(f64::from(cx1));
    arr.push(f64::from(cy1));
    arr.push(f64::from(cx2));
    arr.push(f64::from(cy2));
    Value::Array(arr)
}

/// Updates `timelines[timeline_index].keys[key_index].curve` on an authored
/// `AnimationClip2D` TOML document, recording one undo step.
pub fn set_clip_2d_key_curve(
    session: &mut EditorSession,
    clip_asset_id: &str,
    timeline_index: usize,
    key_index: usize,
    curve: &AuthoredKeyCurve2D,
) -> EditorCommandResult {
    let cloned_curve = curve.clone();
    let outcome = session.edit_context().project(|service, state| {
        rewrite_toml_asset_journaled(
            service,
            state,
            clip_asset_id,
            &[ANIMATION_CLIP_2D_TYPE],
            format!("Edit 2D clip key curve (timeline {timeline_index}, key {key_index})"),
            |_, doc| apply_key_curve_edit(doc, timeline_index, key_index, &cloned_curve),
        )
    });
    commit_authoring_operation(session, outcome, "Edit 2D clip key curve failed")
}

fn apply_key_curve_edit(
    doc: &mut DocumentMut,
    timeline_index: usize,
    key_index: usize,
    curve: &AuthoredKeyCurve2D,
) -> Result<(), EditorProjectError> {
    let timelines = doc
        .get_mut("timelines")
        .and_then(Item::as_array_of_tables_mut)
        .ok_or_else(|| invalid_edit("AnimationClip2D document has no [[timelines]] array"))?;
    let tl_count = timelines.len();
    let tl = timelines.get_mut(timeline_index).ok_or_else(|| {
        invalid_edit(format!(
            "timeline index {timeline_index} is out of range (timeline count {tl_count})"
        ))
    })?;
    let keys = tl
        .get_mut("keys")
        .and_then(Item::as_array_of_tables_mut)
        .ok_or_else(|| invalid_edit(format!("timeline {timeline_index} has no [[timelines.keys]] array")))?;
    let key_count = keys.len();
    if key_index >= key_count {
        return Err(invalid_edit(format!(
            "key index {key_index} is out of range (key count {key_count})"
        )));
    }
    let t0 = read_toml_time(keys.get(key_index).and_then(|k| k.get("time")))
        .ok_or_else(|| invalid_edit(format!("key {key_index} is missing finite 'time'")))?;
    let next_t = keys
        .get(key_index + 1)
        .and_then(|next| read_toml_time(next.get("time")));

    let validate_channel = |handles: [f32; 4]| -> Result<(), EditorProjectError> {
        if handles.iter().any(|v| !v.is_finite()) {
            return Err(invalid_edit("Bezier handle coordinates must be finite"));
        }
        if let Some(t1) = next_t {
            if t1 <= t0 {
                return Err(invalid_edit(format!(
                    "key {key_index} time {t0} must strictly precede next key time {t1}"
                )));
            }
            validate_bezier_handles_2d(t0, t1, handles).map_err(invalid_edit)?;
        }
        Ok(())
    };

    match curve {
        AuthoredKeyCurve2D::Linear | AuthoredKeyCurve2D::Stepped => {}
        AuthoredKeyCurve2D::SingleBezier(handles) => validate_channel(*handles)?,
        AuthoredKeyCurve2D::MultiBezier(channels) => {
            for &ch in channels {
                validate_channel(ch)?;
            }
        }
    }

    let key_tbl = keys.get_mut(key_index).expect("checked index");
    match curve {
        AuthoredKeyCurve2D::Linear => {
            key_tbl.remove("curve");
        }
        AuthoredKeyCurve2D::Stepped => {
            key_tbl["curve"] = toml_edit::value("stepped");
        }
        AuthoredKeyCurve2D::SingleBezier(handles) => {
            key_tbl["curve"] = Item::Value(handle_to_toml_array(*handles));
        }
        AuthoredKeyCurve2D::MultiBezier(channels) => {
            let mut outer = Array::new();
            for &ch in channels {
                outer.push(handle_to_toml_array(ch));
            }
            key_tbl["curve"] = Item::Value(Value::Array(outer));
        }
    }
    Ok(())
}

/// Isolated, side-effect-free 2D skeletal clip scrub previewer: evaluates
/// `AnimationClip2D` at any playhead `time` onto an owned `SkeletonPose2D` and
/// `DeformState2D` without spawning world entities, firing event tags, or
/// driving physics bodies.
pub struct SkeletalClipPreview2D {
    skeleton: Arc<Skeleton2D>,
    skin: Option<Arc<Skin2D>>,
    clip_id: AssetId,
    clip: Arc<AnimationClip2D>,
    pose: SkeletonPose2D,
    deform: DeformState2D,
    constraints: SkeletonConstraintState2D,
    mixer: TrackMixer2D,
}

impl SkeletalClipPreview2D {
    pub fn new(skeleton: Arc<Skeleton2D>, skin: Option<Arc<Skin2D>>, clip: Arc<AnimationClip2D>) -> Self {
        let clip_id = AssetId::new();
        let pose = SkeletonPose2D::new(&skeleton);
        let constraints = SkeletonConstraintState2D::new(&skeleton);
        let mut mixer = TrackMixer2D::new();
        let _ = mixer.set_animation(
            0,
            clip_id,
            TrackPlayOptions2D {
                loop_mode: LoopMode::Once,
                ..TrackPlayOptions2D::default()
            },
        );
        Self {
            skeleton,
            skin,
            clip_id,
            clip,
            pose,
            deform: DeformState2D::new(),
            constraints,
            mixer,
        }
    }

    /// Scrubs the preview to `time` seconds (`>= 0.0`), updating [`Self::pose`]
    /// and [`Self::deform_state`] deterministically with zero tag side effects.
    pub fn scrub_to(&mut self, time: f32) {
        let clamped = if time.is_finite() { time.max(0.0) } else { 0.0 };
        if let Some(entry) = self.mixer.track_mut(0) {
            let _ = entry.seek_raw_cursor(clamped);
        }
        let clip_id = self.clip_id;
        let clip_ref = &self.clip;
        let _ = self.mixer.step_and_apply(
            &self.skeleton,
            &mut self.pose,
            &mut self.deform,
            &mut self.constraints,
            &TrackMixerApplyContext2D {
                skin: self.skin.as_deref(),
                custom_skin: None,
                delta_seconds: 0.0,
            },
            |id| (id == clip_id).then_some(clip_ref.as_ref()),
        );
    }

    pub fn pose(&self) -> &SkeletonPose2D {
        &self.pose
    }

    pub fn deform_state(&self) -> &DeformState2D {
        &self.deform
    }

    pub fn deform_offsets(&self, slot: u16, attachment: &str) -> Option<&[Vec2]> {
        self.deform.offsets(slot, attachment)
    }
}

//! Undoable 2D skeletal keyframe curve authoring (`Linear`, `Stepped`, single-
//! and multi-channel `[cx1, cy1, cx2, cy2]` Bezier tangents), per-channel key
//! curve inspection/editing, and isolated side-effect-free
//! [`SkeletalClipPreview2D`] pose/FFD scrubbing.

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
use serde::{Deserialize, Serialize};
use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, Value};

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

/// Scalar span interpolation for one channel of a 2D clip timeline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", content = "handles", rename_all = "snake_case")]
pub enum ScalarSpanCurve2D {
    #[default]
    Linear,
    Stepped,
    Bezier([f32; 4]),
}

/// One scalar keyframe `(time, value, curve)` on a single channel of an
/// `AnimationClip2D` timeline.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChannelKeyEdit2D {
    pub time: f32,
    pub value: f32,
    #[serde(default)]
    pub curve: ScalarSpanCurve2D,
}

impl ChannelKeyEdit2D {
    pub fn parse_list(json: &serde_json::Value) -> Result<Vec<Self>, String> {
        serde_json::from_value::<Vec<Self>>(json.clone()).map_err(|err| format!("Invalid channel keyframe list: {err}"))
    }
}

/// Metadata and keyframe points for one scalar curve channel in an authored
/// `AnimationClip2D` TOML document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClipChannelDescriptor2D {
    pub timeline_index: usize,
    pub channel_index: usize,
    pub channel_count: usize,
    pub kind: String,
    pub label: String,
    pub unit: String,
    pub keys: Vec<ChannelKeyEdit2D>,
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

fn read_toml_num(val: &Value) -> Option<f32> {
    let n = val.as_float().or_else(|| val.as_integer().map(|v| v as f64))? as f32;
    n.is_finite().then_some(n)
}

fn read_toml_time(item: Option<&Item>) -> Option<f32> {
    let val = item?.as_value()?;
    read_toml_num(val)
}

fn read_toml_handle_4(arr: &Array) -> Option<[f32; 4]> {
    if arr.len() != 4 {
        return None;
    }
    Some([
        read_toml_num(arr.get(0)?)?,
        read_toml_num(arr.get(1)?)?,
        read_toml_num(arr.get(2)?)?,
        read_toml_num(arr.get(3)?)?,
    ])
}

fn read_key_channel_curve(key_tbl: &Table, channel_index: usize) -> ScalarSpanCurve2D {
    let Some(item) = key_tbl.get("curve") else {
        return ScalarSpanCurve2D::Linear;
    };
    if let Some(s) = item.as_str() {
        return if s.eq_ignore_ascii_case("stepped") {
            ScalarSpanCurve2D::Stepped
        } else {
            ScalarSpanCurve2D::Linear
        };
    }
    let Some(arr) = item.as_array() else {
        return ScalarSpanCurve2D::Linear;
    };
    if let Some(h) = read_toml_handle_4(arr) {
        return ScalarSpanCurve2D::Bezier(h);
    }
    arr.get(channel_index)
        .and_then(Value::as_array)
        .and_then(read_toml_handle_4)
        .map_or(ScalarSpanCurve2D::Linear, ScalarSpanCurve2D::Bezier)
}

fn handle_to_toml_array([cx1, cy1, cx2, cy2]: [f32; 4]) -> Value {
    let mut arr = Array::new();
    arr.push(f64::from(cx1));
    arr.push(f64::from(cy1));
    arr.push(f64::from(cx2));
    arr.push(f64::from(cy2));
    Value::Array(arr)
}

fn channel_unit_and_suffix(kind: &str, channel_index: usize) -> (&'static str, &'static str) {
    match kind {
        "bone_rotate" => ("rad", "rot"),
        "bone_translate" => ("u", if channel_index == 0 { "x" } else { "y" }),
        "bone_scale" => ("x", if channel_index == 0 { "sx" } else { "sy" }),
        "bone_shear" => ("rad", if channel_index == 0 { "shx" } else { "shy" }),
        "slot_color" | "slot_two_color" => (
            "",
            ["r", "g", "b", "a", "dr", "dg", "db", "da"]
                .get(channel_index)
                .copied()
                .unwrap_or("c"),
        ),
        _ => ("", ["c0", "c1", "c2", "c3"].get(channel_index).copied().unwrap_or("ch")),
    }
}

/// Parses scalar curve channels from an authored `AnimationClip2D` TOML document.
pub fn inspect_clip_2d_channels(doc_text: &str) -> Result<(f32, Vec<ClipChannelDescriptor2D>), String> {
    let doc = doc_text
        .parse::<DocumentMut>()
        .map_err(|err| format!("Invalid AnimationClip2D TOML: {err}"))?;
    let duration = read_toml_time(doc.get("duration")).unwrap_or(1.0).max(0.001);
    let mut out = Vec::new();
    let Some(timelines) = doc.get("timelines").and_then(Item::as_array_of_tables) else {
        return Ok((duration, out));
    };
    for (tl_idx, tl) in timelines.iter().enumerate() {
        let kind = tl.get("kind").and_then(Item::as_str).unwrap_or("unknown");
        let Some(keys) = tl.get("keys").and_then(Item::as_array_of_tables) else {
            continue;
        };
        let Some(first_vals) = keys.get(0).and_then(|k| k.get("values")).and_then(Item::as_array) else {
            continue;
        };
        let arity = first_vals.len();
        if arity == 0 || first_vals.iter().any(|v| read_toml_num(v).is_none()) {
            continue;
        }
        let target_label = tl
            .get("bone")
            .and_then(Item::as_integer)
            .map(|b| format!("bone {b}"))
            .or_else(|| tl.get("slot").and_then(Item::as_integer).map(|s| format!("slot {s}")))
            .or_else(|| {
                tl.get("constraint")
                    .and_then(Item::as_integer)
                    .map(|c| format!("constraint {c}"))
            })
            .unwrap_or_else(|| format!("lane {tl_idx}"));
        for ch_idx in 0..arity {
            let (unit, suffix) = channel_unit_and_suffix(kind, ch_idx);
            let mut ch_keys = Vec::with_capacity(keys.len());
            for key_tbl in keys.iter() {
                let Some(t) = read_toml_time(key_tbl.get("time")) else {
                    continue;
                };
                let val = key_tbl
                    .get("values")
                    .and_then(Item::as_array)
                    .and_then(|a| a.get(ch_idx))
                    .and_then(read_toml_num)
                    .unwrap_or(0.0);
                let curve = read_key_channel_curve(key_tbl, ch_idx);
                ch_keys.push(ChannelKeyEdit2D {
                    time: t,
                    value: val,
                    curve,
                });
            }
            if !ch_keys.is_empty() {
                out.push(ClipChannelDescriptor2D {
                    timeline_index: tl_idx,
                    channel_index: ch_idx,
                    channel_count: arity,
                    kind: kind.to_owned(),
                    label: format!("{kind} ({target_label}).{suffix}"),
                    unit: unit.to_owned(),
                    keys: ch_keys,
                });
            }
        }
    }
    Ok((duration, out))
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

/// Commits an edited scalar curve channel (`time`, `values[channel_index]`, and
/// `curve`) back onto `timelines[timeline_index]` of an authored
/// `AnimationClip2D` TOML document as one undo step.
pub fn set_clip_2d_channel_keys(
    session: &mut EditorSession,
    clip_asset_id: &str,
    timeline_index: usize,
    channel_index: usize,
    keys: &[ChannelKeyEdit2D],
) -> EditorCommandResult {
    let owned = keys.to_vec();
    let outcome = session.edit_context().project(|service, state| {
        rewrite_toml_asset_journaled(
            service,
            state,
            clip_asset_id,
            &[ANIMATION_CLIP_2D_TYPE],
            format!("Edit 2D clip curve (timeline {timeline_index}, channel {channel_index})"),
            |_, doc| apply_channel_keys_edit(doc, timeline_index, channel_index, &owned),
        )
    });
    commit_authoring_operation(session, outcome, "Edit 2D clip channel curve failed")
}

fn validate_edited_channel_keys(keys: &[ChannelKeyEdit2D]) -> Result<(), EditorProjectError> {
    if keys.is_empty() {
        return Err(invalid_edit("channel curve must keep at least 1 keyframe"));
    }
    for (idx, key) in keys.iter().enumerate() {
        if !key.time.is_finite() || key.time < 0.0 || !key.value.is_finite() {
            return Err(invalid_edit(format!(
                "key {idx} time and value must be finite with time >= 0"
            )));
        }
        if let Some(next) = keys.get(idx + 1) {
            if next.time <= key.time {
                return Err(invalid_edit(format!(
                    "key {idx} time {} must strictly precede next key time {}",
                    key.time, next.time
                )));
            }
            if let ScalarSpanCurve2D::Bezier(handles) = key.curve {
                validate_bezier_handles_2d(key.time, next.time, handles).map_err(invalid_edit)?;
            }
        }
    }
    Ok(())
}

fn sample_old_channel_linear(old_rows: &[(f32, Vec<f32>)], ch: usize, t: f32) -> f32 {
    if old_rows.is_empty() {
        return 0.0;
    }
    if t <= old_rows[0].0 || old_rows.len() == 1 {
        return old_rows[0].1.get(ch).copied().unwrap_or(0.0);
    }
    let last = &old_rows[old_rows.len() - 1];
    if t >= last.0 {
        return last.1.get(ch).copied().unwrap_or(0.0);
    }
    let seg = old_rows
        .partition_point(|(kt, _)| *kt <= t)
        .saturating_sub(1)
        .min(old_rows.len() - 2);
    let (t0, ref v0) = old_rows[seg];
    let (t1, ref v1) = old_rows[seg + 1];
    let y0 = v0.get(ch).copied().unwrap_or(0.0);
    let y1 = v1.get(ch).copied().unwrap_or(0.0);
    let span = (t1 - t0).max(1e-6);
    y0 + (y1 - y0) * ((t - t0) / span).clamp(0.0, 1.0)
}

fn write_key_curve_on_table(
    tbl: &mut Table,
    arity: usize,
    channel_index: usize,
    span: ScalarSpanCurve2D,
    t0: f32,
    next_t: Option<f32>,
    old_tbl: Option<&Table>,
) {
    if arity == 1 || matches!(span, ScalarSpanCurve2D::Stepped) {
        match span {
            ScalarSpanCurve2D::Linear => {
                tbl.remove("curve");
            }
            ScalarSpanCurve2D::Stepped => {
                tbl["curve"] = toml_edit::value("stepped");
            }
            ScalarSpanCurve2D::Bezier(handles) => {
                tbl["curve"] = Item::Value(handle_to_toml_array(handles));
            }
        }
        return;
    }
    let t1 = next_t.unwrap_or(t0 + 1.0);
    let default_linear = [t0 + (t1 - t0) / 3.0, 0.0, t0 + (t1 - t0) * 2.0 / 3.0, 0.0];
    let mut per_ch = Vec::with_capacity(arity);
    let mut any_bezier = false;
    for ch in 0..arity {
        let mode = if ch == channel_index {
            span
        } else {
            old_tbl.map_or(ScalarSpanCurve2D::Linear, |old| read_key_channel_curve(old, ch))
        };
        match mode {
            ScalarSpanCurve2D::Bezier(mut h) => {
                if t1 >= t0 {
                    h[0] = h[0].clamp(t0, t1);
                    h[2] = h[2].clamp(t0, t1);
                }
                any_bezier = true;
                per_ch.push(h);
            }
            ScalarSpanCurve2D::Linear | ScalarSpanCurve2D::Stepped => per_ch.push(default_linear),
        }
    }
    if !any_bezier {
        tbl.remove("curve");
    } else {
        let mut outer = Array::new();
        for h in per_ch {
            outer.push(handle_to_toml_array(h));
        }
        tbl["curve"] = Item::Value(Value::Array(outer));
    }
}

fn apply_channel_keys_edit(
    doc: &mut DocumentMut,
    timeline_index: usize,
    channel_index: usize,
    edited: &[ChannelKeyEdit2D],
) -> Result<(), EditorProjectError> {
    validate_edited_channel_keys(edited)?;
    let last_t = edited.last().map_or(0.0, |k| k.time);
    let cur_dur = read_toml_time(doc.get("duration")).unwrap_or(0.0);
    if last_t > cur_dur {
        doc["duration"] = toml_edit::value(f64::from(last_t));
    }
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
    let existing = tl
        .get("keys")
        .and_then(Item::as_array_of_tables)
        .ok_or_else(|| invalid_edit(format!("timeline {timeline_index} has no [[timelines.keys]] array")))?;
    let arity = existing
        .get(0)
        .and_then(|k| k.get("values"))
        .and_then(Item::as_array)
        .map_or(1, Array::len)
        .max(1);
    if channel_index >= arity {
        return Err(invalid_edit(format!(
            "channel index {channel_index} exceeds timeline channel count {arity}"
        )));
    }
    let old_tables: Vec<Table> = existing.iter().cloned().collect();
    let old_rows: Vec<(f32, Vec<f32>)> = old_tables
        .iter()
        .filter_map(|k| {
            let t = read_toml_time(k.get("time"))?;
            let vals: Vec<f32> = k
                .get("values")
                .and_then(Item::as_array)?
                .iter()
                .map(|v| read_toml_num(v).unwrap_or(0.0))
                .collect();
            Some((t, vals))
        })
        .collect();

    let same_len = edited.len() == old_tables.len();
    let mut rebuilt = ArrayOfTables::new();
    for (idx, key) in edited.iter().enumerate() {
        let mut tbl = if same_len {
            old_tables[idx].clone()
        } else {
            Table::new()
        };
        tbl["time"] = toml_edit::value(f64::from(key.time));
        let mut arr = Array::new();
        for ch in 0..arity {
            let v = if ch == channel_index {
                key.value
            } else if same_len {
                old_rows.get(idx).and_then(|(_, r)| r.get(ch).copied()).unwrap_or(0.0)
            } else {
                sample_old_channel_linear(&old_rows, ch, key.time)
            };
            arr.push(f64::from(v));
        }
        tbl["values"] = Item::Value(Value::Array(arr));
        let next_t = edited.get(idx + 1).map(|n| n.time);
        write_key_curve_on_table(
            &mut tbl,
            arity,
            channel_index,
            key.curve,
            key.time,
            next_t,
            same_len.then(|| &old_tables[idx]),
        );
        rebuilt.push(tbl);
    }
    tl["keys"] = Item::ArrayOfTables(rebuilt);
    Ok(())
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

impl std::fmt::Debug for SkeletalClipPreview2D {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SkeletalClipPreview2D")
            .field("clip_id", &self.clip_id)
            .field("bone_count", &self.pose.bone_count())
            .finish()
    }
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

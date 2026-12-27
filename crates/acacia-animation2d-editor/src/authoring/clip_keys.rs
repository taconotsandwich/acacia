//! Undoable 2D skeletal keyframe curve authoring (`Linear`, `Stepped`, single-
//! and multi-channel `[cx1, cy1, cx2, cy2]` Bezier tangents), per-channel key
//! curve inspection/editing, and isolated side-effect-free
//! [`SkeletalClipPreview2D`] pose/FFD scrubbing.

use std::sync::Arc;

use acacia_animation_core::LoopMode;
use acacia_animation2d::skeleton::{Skeleton2D, SkeletonConstraintState2D, SkeletonPose2D, Skin2D};
use acacia_animation2d::tracks::{
    AnimationClip2D, DeformState2D, TrackMixer2D, TrackMixerApplyContext2D, TrackPlayOptions2D, evaluate_bezier_2d,
    validate_bezier_handles_2d,
};
use acacia_core::AssetId;
use acacia_editor::project::EditorProjectError;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use glam::Vec2;
use serde::{Deserialize, Serialize};
use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, Value};

use super::{ANIMATION_CLIP_2D_TYPE, commit_authoring_operation, invalid_edit, rewrite_toml_asset_journaled};

const TIME_MATCH_EPS: f32 = 1e-5;
const LINEAR_HANDLE_EPS: f32 = 1e-4;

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

fn linear_bezier_handles(t0: f32, v0: f32, t1: f32, v1: f32) -> [f32; 4] {
    let dt = t1 - t0;
    let dv = v1 - v0;
    [
        t0 + dt / 3.0,
        v0 + dv / 3.0,
        t0 + dt * (2.0 / 3.0),
        v0 + dv * (2.0 / 3.0),
    ]
}

fn is_collinear_linear_handles(t0: f32, v0: f32, t1: f32, v1: f32, handles: [f32; 4]) -> bool {
    let expected = linear_bezier_handles(t0, v0, t1, v1);
    let scale = (v1 - v0).abs().max((t1 - t0).abs()).max(1.0);
    let tol = LINEAR_HANDLE_EPS * scale;
    (handles[0] - expected[0]).abs() <= tol
        && (handles[1] - expected[1]).abs() <= tol
        && (handles[2] - expected[2]).abs() <= tol
        && (handles[3] - expected[3]).abs() <= tol
}

fn read_key_channel_curve_raw(key_tbl: &Table, channel_index: usize) -> ScalarSpanCurve2D {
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

fn read_key_channel_curve(
    key_tbl: &Table,
    arity: usize,
    channel_index: usize,
    t0: f32,
    v0: f32,
    next_tv: Option<(f32, f32)>,
) -> ScalarSpanCurve2D {
    match read_key_channel_curve_raw(key_tbl, channel_index) {
        ScalarSpanCurve2D::Bezier(h) if arity > 1 => {
            if let Some((t1, v1)) = next_tv
                && is_collinear_linear_handles(t0, v0, t1, v1, h)
            {
                ScalarSpanCurve2D::Linear
            } else {
                ScalarSpanCurve2D::Bezier(h)
            }
        }
        other => other,
    }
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
        let key_tables: Vec<&Table> = keys.iter().collect();
        for ch_idx in 0..arity {
            let (unit, suffix) = channel_unit_and_suffix(kind, ch_idx);
            let mut ch_keys = Vec::with_capacity(key_tables.len());
            for (k_idx, &key_tbl) in key_tables.iter().enumerate() {
                let Some(t) = read_toml_time(key_tbl.get("time")) else {
                    continue;
                };
                let val = key_tbl
                    .get("values")
                    .and_then(Item::as_array)
                    .and_then(|a| a.get(ch_idx))
                    .and_then(read_toml_num)
                    .unwrap_or(0.0);
                let next_tv = key_tables.get(k_idx + 1).and_then(|next_tbl| {
                    let nt = read_toml_time(next_tbl.get("time"))?;
                    let nv = next_tbl
                        .get("values")
                        .and_then(Item::as_array)
                        .and_then(|a| a.get(ch_idx))
                        .and_then(read_toml_num)
                        .unwrap_or(val);
                    Some((nt, nv))
                });
                let curve = read_key_channel_curve(key_tbl, arity, ch_idx, t, val, next_tv);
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

#[derive(Clone)]
struct OldKeyRecord {
    time: f32,
    values: Vec<f32>,
    curves: Vec<ScalarSpanCurve2D>,
    table: Table,
}

fn solve_bezier_u_for_time(t0: f32, cx1: f32, cx2: f32, t1: f32, time: f32) -> f32 {
    if time <= t0 {
        return 0.0;
    }
    if time >= t1 || (t1 - t0).abs() <= 1e-7 {
        return 1.0;
    }
    let eval_x = |u: f32| -> f32 {
        let inv = 1.0 - u;
        inv * inv * inv * t0 + 3.0 * inv * inv * u * cx1 + 3.0 * inv * u * u * cx2 + u * u * u * t1
    };
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    for _ in 0..24 {
        let mid = 0.5 * (lo + hi);
        if eval_x(mid) < time {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

fn split_cubic_bezier(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, u: f32) -> ([Vec2; 4], [Vec2; 4]) {
    let p01 = p0.lerp(p1, u);
    let p12 = p1.lerp(p2, u);
    let p23 = p2.lerp(p3, u);
    let p012 = p01.lerp(p12, u);
    let p123 = p12.lerp(p23, u);
    let m = p012.lerp(p123, u);
    ([p0, p01, p012, m], [m, p123, p23, p3])
}

fn subdivide_cubic_bezier_span(
    t0: f32,
    y0: f32,
    handles: [f32; 4],
    t1: f32,
    y1: f32,
    sub_t0: f32,
    sub_t1: f32,
) -> [f32; 4] {
    let p0 = Vec2::new(t0, y0);
    let p1 = Vec2::new(handles[0].clamp(t0, t1), handles[1]);
    let p2 = Vec2::new(handles[2].clamp(t0, t1), handles[3]);
    let p3 = Vec2::new(t1, y1);
    let u1 = solve_bezier_u_for_time(t0, p1.x, p2.x, t1, sub_t1);
    let (left_to_end, _) = split_cubic_bezier(p0, p1, p2, p3, u1);
    let u0_raw = solve_bezier_u_for_time(t0, p1.x, p2.x, t1, sub_t0);
    let v0 = if u1 > 1e-6 { (u0_raw / u1).clamp(0.0, 1.0) } else { 0.0 };
    let (_, sub_span) = split_cubic_bezier(left_to_end[0], left_to_end[1], left_to_end[2], left_to_end[3], v0);
    let lo = sub_t0.min(sub_t1);
    let hi = sub_t0.max(sub_t1);
    [
        sub_span[1].x.clamp(lo, hi),
        sub_span[1].y,
        sub_span[2].x.clamp(lo, hi),
        sub_span[2].y,
    ]
}

fn evaluate_old_channel_curve(old_keys: &[OldKeyRecord], ch: usize, t: f32) -> f32 {
    if old_keys.is_empty() {
        return 0.0;
    }
    if t <= old_keys[0].time || old_keys.len() == 1 {
        return old_keys[0].values.get(ch).copied().unwrap_or(0.0);
    }
    let last = &old_keys[old_keys.len() - 1];
    if t >= last.time {
        return last.values.get(ch).copied().unwrap_or(0.0);
    }
    let seg = old_keys
        .partition_point(|k| k.time <= t)
        .saturating_sub(1)
        .min(old_keys.len() - 2);
    let k0 = &old_keys[seg];
    let k1 = &old_keys[seg + 1];
    let y0 = k0.values.get(ch).copied().unwrap_or(0.0);
    let y1 = k1.values.get(ch).copied().unwrap_or(0.0);
    let mode = k0.curves.get(ch).copied().unwrap_or(ScalarSpanCurve2D::Linear);
    match mode {
        ScalarSpanCurve2D::Stepped => y0,
        ScalarSpanCurve2D::Linear => {
            let span = (k1.time - k0.time).max(1e-6);
            y0 + (y1 - y0) * ((t - k0.time) / span).clamp(0.0, 1.0)
        }
        ScalarSpanCurve2D::Bezier(handles) => evaluate_bezier_2d(k0.time, y0, handles, k1.time, y1, t),
    }
}

fn resolve_sibling_span_curve(
    old_keys: &[OldKeyRecord],
    matched_old_idx: Option<usize>,
    matched_next_old_idx: Option<usize>,
    ch: usize,
    sub_t0: f32,
    next_t: Option<f32>,
) -> ScalarSpanCurve2D {
    let Some(sub_t1) = next_t else {
        return matched_old_idx
            .and_then(|j| old_keys.get(j))
            .and_then(|k| k.curves.get(ch).copied())
            .unwrap_or(ScalarSpanCurve2D::Linear);
    };
    if let (Some(j0), Some(j1)) = (matched_old_idx, matched_next_old_idx)
        && j1 == j0 + 1
        && let Some(k0) = old_keys.get(j0)
        && (k0.time - sub_t0).abs() <= TIME_MATCH_EPS
        && old_keys
            .get(j1)
            .is_some_and(|k1| (k1.time - sub_t1).abs() <= TIME_MATCH_EPS)
    {
        return k0.curves.get(ch).copied().unwrap_or(ScalarSpanCurve2D::Linear);
    }
    if old_keys.len() < 2 || sub_t0 >= old_keys[old_keys.len() - 1].time || sub_t1 <= old_keys[0].time {
        return ScalarSpanCurve2D::Linear;
    }
    let seg = old_keys
        .partition_point(|k| k.time <= sub_t0 + TIME_MATCH_EPS)
        .saturating_sub(1)
        .min(old_keys.len() - 2);
    let k0 = &old_keys[seg];
    let k1 = &old_keys[seg + 1];
    let mode = k0.curves.get(ch).copied().unwrap_or(ScalarSpanCurve2D::Linear);
    match mode {
        ScalarSpanCurve2D::Linear => ScalarSpanCurve2D::Linear,
        ScalarSpanCurve2D::Stepped => ScalarSpanCurve2D::Stepped,
        ScalarSpanCurve2D::Bezier(handles) => {
            if sub_t1 <= k1.time + TIME_MATCH_EPS && sub_t0 >= k0.time - TIME_MATCH_EPS {
                let y0 = k0.values.get(ch).copied().unwrap_or(0.0);
                let y1 = k1.values.get(ch).copied().unwrap_or(0.0);
                ScalarSpanCurve2D::Bezier(subdivide_cubic_bezier_span(
                    k0.time, y0, handles, k1.time, y1, sub_t0, sub_t1,
                ))
            } else {
                let lo = sub_t0.min(sub_t1);
                let hi = sub_t0.max(sub_t1);
                ScalarSpanCurve2D::Bezier([
                    handles[0].clamp(lo, hi),
                    handles[1],
                    handles[2].clamp(lo, hi),
                    handles[3],
                ])
            }
        }
    }
}

fn write_key_curve_on_table(
    tbl: &mut Table,
    per_channel_modes: &[ScalarSpanCurve2D],
    t0: f32,
    cur_vals: &[f32],
    next_t_vals: Option<(f32, &[f32])>,
) -> Result<(), EditorProjectError> {
    let arity = per_channel_modes.len();
    if arity == 1 {
        match per_channel_modes[0] {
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
        return Ok(());
    }
    let stepped_count = per_channel_modes
        .iter()
        .filter(|m| matches!(m, ScalarSpanCurve2D::Stepped))
        .count();
    if stepped_count == arity {
        tbl["curve"] = toml_edit::value("stepped");
        return Ok(());
    }
    if stepped_count > 0 {
        return Err(invalid_edit(
            "coupled multi-channel key cannot mix 'stepped' with linear or Bezier channels; \
             keep all channels of the key stepped or use single-channel timelines",
        ));
    }
    let any_bezier = per_channel_modes
        .iter()
        .any(|m| matches!(m, ScalarSpanCurve2D::Bezier(_)));
    if !any_bezier {
        tbl.remove("curve");
        return Ok(());
    }
    let (t1, next_vals) = match next_t_vals {
        Some((nt, nv)) => (nt, nv),
        None => (t0 + 1.0, cur_vals),
    };
    let mut outer = Array::new();
    for (ch, &mode) in per_channel_modes.iter().enumerate() {
        let h = match mode {
            ScalarSpanCurve2D::Bezier(mut handles) => {
                if t1 >= t0 {
                    handles[0] = handles[0].clamp(t0, t1);
                    handles[2] = handles[2].clamp(t0, t1);
                }
                handles
            }
            ScalarSpanCurve2D::Linear => {
                let v0 = cur_vals.get(ch).copied().unwrap_or(0.0);
                let v1 = next_vals.get(ch).copied().unwrap_or(v0);
                linear_bezier_handles(t0, v0, t1, v1)
            }
            ScalarSpanCurve2D::Stepped => unreachable!("checked stepped_count == 0"),
        };
        outer.push(handle_to_toml_array(h));
    }
    tbl["curve"] = Item::Value(Value::Array(outer));
    Ok(())
}

fn match_edited_keys_to_old(edited: &[ChannelKeyEdit2D], old_keys: &[OldKeyRecord]) -> Vec<Option<usize>> {
    let mut used = vec![false; old_keys.len()];
    let mut matched = vec![None; edited.len()];
    for (i, key) in edited.iter().enumerate() {
        if let Some(j) = old_keys
            .iter()
            .enumerate()
            .position(|(j, old)| !used[j] && (old.time - key.time).abs() <= TIME_MATCH_EPS)
        {
            used[j] = true;
            matched[i] = Some(j);
        }
    }
    if edited.len() == old_keys.len() {
        for i in 0..edited.len() {
            if matched[i].is_none() && !used[i] {
                used[i] = true;
                matched[i] = Some(i);
            }
        }
    }
    matched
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

    let raw_tables: Vec<Table> = existing.iter().cloned().collect();
    let raw_tv: Vec<(f32, Vec<f32>)> = raw_tables
        .iter()
        .map(|k| {
            let t = read_toml_time(k.get("time")).unwrap_or(0.0);
            let vals: Vec<f32> = (0..arity)
                .map(|ch| {
                    k.get("values")
                        .and_then(Item::as_array)
                        .and_then(|a| a.get(ch))
                        .and_then(read_toml_num)
                        .unwrap_or(0.0)
                })
                .collect();
            (t, vals)
        })
        .collect();
    let old_keys: Vec<OldKeyRecord> = raw_tables
        .into_iter()
        .enumerate()
        .map(|(k_idx, table)| {
            let (t, ref vals) = raw_tv[k_idx];
            let curves = (0..arity)
                .map(|ch| {
                    let next_tv = raw_tv
                        .get(k_idx + 1)
                        .map(|(nt, nv)| (*nt, nv.get(ch).copied().unwrap_or(vals[ch])));
                    read_key_channel_curve(&table, arity, ch, t, vals[ch], next_tv)
                })
                .collect();
            OldKeyRecord {
                time: t,
                values: vals.clone(),
                curves,
                table,
            }
        })
        .collect();

    let matched = match_edited_keys_to_old(edited, &old_keys);
    let mut new_values: Vec<Vec<f32>> = Vec::with_capacity(edited.len());
    for (idx, key) in edited.iter().enumerate() {
        let mut row = Vec::with_capacity(arity);
        for ch in 0..arity {
            let v = if ch == channel_index {
                key.value
            } else if let Some(old_j) = matched[idx] {
                old_keys[old_j].values.get(ch).copied().unwrap_or(0.0)
            } else {
                evaluate_old_channel_curve(&old_keys, ch, key.time)
            };
            row.push(v);
        }
        new_values.push(row);
    }

    let mut rebuilt = ArrayOfTables::new();
    for (idx, key) in edited.iter().enumerate() {
        let mut tbl = match matched[idx] {
            Some(old_j) => old_keys[old_j].table.clone(),
            None => Table::new(),
        };
        tbl["time"] = toml_edit::value(f64::from(key.time));
        let mut arr = Array::new();
        for &v in &new_values[idx] {
            arr.push(f64::from(v));
        }
        tbl["values"] = Item::Value(Value::Array(arr));

        let next_t = edited.get(idx + 1).map(|n| n.time);
        let next_old = matched.get(idx + 1).copied().flatten();
        let mut modes = Vec::with_capacity(arity);
        for ch in 0..arity {
            if ch == channel_index {
                modes.push(key.curve);
            } else {
                modes.push(resolve_sibling_span_curve(
                    &old_keys,
                    matched[idx],
                    next_old,
                    ch,
                    key.time,
                    next_t,
                ));
            }
        }
        let next_t_vals = next_t.zip(new_values.get(idx + 1)).map(|(nt, nv)| (nt, nv.as_slice()));
        write_key_curve_on_table(&mut tbl, &modes, key.time, &new_values[idx], next_t_vals)?;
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

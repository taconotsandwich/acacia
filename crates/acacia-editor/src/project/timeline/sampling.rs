use std::collections::HashMap;

use acacia_animation3d::{AnimationCurve, InterpolationMode, Keyframe};
use acacia_node::NodeFile;
use glam::{Quat, Vec3};

use crate::state::{
    EditorState, TimelineSampleEdit, TimelineSampleValue, normalize_active_components,
};

use super::super::paths::open_project_dir_from_state;
use super::super::{is_timeline_type, read_data_document};
use super::descriptor::{TimelineTrackDescriptor, timeline_track_descriptor};
use super::timeline_number;

/// A clip parsed for sampling: its placement on the lane plus the value curve.
struct TimelineSampleClip<V>
where
    V: serde::Serialize,
{
    start: f32,
    duration: f32,
    speed: f32,
    blend_in: f32,
    blend_out: f32,
    curve: AnimationCurve<V>,
}

/// Local time inside a clip after its speed multiplier (C# `ClipLocalTime`).
/// Zero-duration event clips report local time 0.
fn timeline_clip_local_time(start: f32, duration: f32, speed: f32, time: f32) -> f32 {
    if duration <= 0.0 {
        0.0
    } else {
        (time - start) * speed
    }
}

/// Equality within the C# runtime's relative tolerance (`AcaciaMath.Approximately`:
/// `|a - b| < max(1e-6 * max(|a|, |b|), f32::EPSILON * 8)`). Used for zero-duration
/// clip membership so it agrees with `TimelineSampler` at non-trivial start times,
/// where an absolute `f32::EPSILON` would diverge (e.g. start = 5.0).
fn timeline_approximately(a: f32, b: f32) -> bool {
    (a - b).abs() < (1e-6_f32 * a.abs().max(b.abs())).max(f32::EPSILON * 8.0)
}

/// Whether `time` falls within a clip's half-open `[start, start + duration)`
/// span (C# `FindActiveClips` membership). A zero-duration event clip is active
/// only at its exact start time (within the runtime's relative tolerance).
fn timeline_clip_is_active(start: f32, duration: f32, time: f32) -> bool {
    if duration <= 0.0 {
        timeline_approximately(time, start)
    } else {
        time >= start && time < start + duration
    }
}

/// Blend weight a clip contributes at `time` (C# `ClipBlendWeight`): 1 inside the
/// clip, lifted/dropped by linear in/out ramps. The editor cannot yet author
/// non-linear blend-curve ramps, so ramps are sampled linearly here; once a clip
/// has no ramps (the default) the weight is exactly 1 and this is moot.
fn timeline_clip_blend_weight(
    start: f32,
    duration: f32,
    blend_in: f32,
    blend_out: f32,
    time: f32,
) -> f32 {
    if duration <= 0.0 {
        return if timeline_approximately(time, start) {
            1.0
        } else {
            0.0
        };
    }
    let end = start + duration;
    if time < start || time >= end {
        return 0.0;
    }
    let mut weight = 1.0_f32;
    if blend_in > 0.0 {
        let into_clip = time - start;
        if into_clip < blend_in {
            weight = weight.min(into_clip / blend_in);
        }
    }
    if blend_out > 0.0 {
        let until_end = end - time;
        if until_end < blend_out {
            weight = weight.min(until_end / blend_out);
        }
    }
    weight
}

/// Parse a clip's `interpolation` key into a curve interpolation mode, defaulting
/// to `Linear` (the C# loader's default).
fn timeline_interpolation_mode(clip: &acacia_binary::Table) -> InterpolationMode {
    match clip
        .get("interpolation")
        .and_then(acacia_binary::Value::as_str)
    {
        Some("Step") => InterpolationMode::Step,
        Some("CubicSpline") => InterpolationMode::CubicSpline,
        _ => InterpolationMode::Linear,
    }
}

/// Read a fixed-length float vector from a keyframe `value` array.
fn timeline_value_components(
    value: Option<&acacia_binary::Value>,
    expected: usize,
) -> Option<Vec<f32>> {
    if expected == 1 && value?.as_array().is_none() {
        return Some(vec![timeline_number(value)]);
    }
    let array = value?.as_array()?;
    if array.len() != expected {
        return None;
    }
    Some(
        array
            .iter()
            .map(|item| timeline_number(Some(item)))
            .collect(),
    )
}

/// Shared placement fields for a sample clip (everything but the typed curve).
fn timeline_sample_clip_timing(clip: &acacia_binary::Table) -> (f32, f32, f32, f32, f32) {
    let start = timeline_number(clip.get("start"));
    let duration = timeline_number(clip.get("duration"));
    let speed = clip
        .get("speed")
        .and_then(acacia_binary::Value::as_float)
        .map_or(1.0, |speed| speed as f32);
    let blend_in = timeline_number(clip.get("blend_in"));
    let blend_out = timeline_number(clip.get("blend_out"));
    (start, duration, speed, blend_in, blend_out)
}

/// Parse a position or scale clip into a Vec3 sample clip. A 2D clip's keys
/// hold fewer than three components, and the rest stay zero.
fn timeline_parse_vec3_clip(
    clip: &acacia_binary::Table,
    components: usize,
) -> Option<TimelineSampleClip<Vec3>> {
    let keyframes_array = clip.get("keyframes")?.as_array()?;
    let mut keyframes = Vec::new();
    for keyframe in keyframes_array {
        let table = keyframe.as_table()?;
        let time = timeline_number(table.get("time"));
        let mut value = Vec3::ZERO;
        for (index, component) in timeline_value_components(table.get("value"), components)?
            .into_iter()
            .enumerate()
        {
            value[index] = component;
        }
        keyframes.push(Keyframe { time, value });
    }
    if keyframes.is_empty() {
        return None;
    }
    let (start, duration, speed, blend_in, blend_out) = timeline_sample_clip_timing(clip);
    Some(TimelineSampleClip {
        start,
        duration,
        speed,
        blend_in,
        blend_out,
        curve: AnimationCurve::new(keyframes, timeline_interpolation_mode(clip)),
    })
}

/// Parse a `TransformRotation` clip into a quaternion sample clip.
fn timeline_parse_quat_clip(clip: &acacia_binary::Table) -> Option<TimelineSampleClip<Quat>> {
    let keyframes_array = clip.get("keyframes")?.as_array()?;
    let mut keyframes = Vec::new();
    for keyframe in keyframes_array {
        let table = keyframe.as_table()?;
        let time = timeline_number(table.get("time"));
        let components = timeline_value_components(table.get("value"), 4)?;
        keyframes.push(Keyframe {
            time,
            value: Quat::from_xyzw(components[0], components[1], components[2], components[3]),
        });
    }
    if keyframes.is_empty() {
        return None;
    }
    let (start, duration, speed, blend_in, blend_out) = timeline_sample_clip_timing(clip);
    Some(TimelineSampleClip {
        start,
        duration,
        speed,
        blend_in,
        blend_out,
        curve: AnimationCurve::new(keyframes, timeline_interpolation_mode(clip)),
    })
}

/// Collect the (<=2) clips active on a track at `time`, in lane order, paired
/// with each clip's blend weight. The spec caps simultaneous overlap at two clips.
fn timeline_active_clips<V>(
    clips: &[acacia_binary::Value],
    time: f32,
    parse: impl Fn(&acacia_binary::Table) -> Option<TimelineSampleClip<V>>,
) -> Vec<(TimelineSampleClip<V>, f32)>
where
    V: serde::Serialize,
{
    let mut active = Vec::new();
    for clip_value in clips {
        let Some(clip_table) = clip_value.as_table() else {
            continue;
        };
        let Some(clip) = parse(clip_table) else {
            continue;
        };
        if !timeline_clip_is_active(clip.start, clip.duration, time) {
            continue;
        }
        let weight = timeline_clip_blend_weight(
            clip.start,
            clip.duration,
            clip.blend_in,
            clip.blend_out,
            time,
        );
        // A clip ramped to weight 0 contributes nothing at runtime (the C#
        // blend pool early-returns on `weight <= 0`, leaving the prior pose), so
        // it must not emit a preview sample either. Dropping it here also keeps
        // the pooled total weight strictly positive downstream.
        if weight <= 0.0 {
            continue;
        }
        active.push((clip, weight));
        if active.len() == 2 {
            break;
        }
    }
    active
}

/// The `(sampled value, blend weight)` contributions a Vec3 (position/scale)
/// track posts at `time`: one per active clip (<=2), mirroring how the C# runtime
/// posts each clip to the per-`(entity, property)` blend pool. Empty when no clip
/// is active, so the node keeps its authored value.
fn timeline_vec3_contributions(
    clips: &[acacia_binary::Value],
    time: f32,
    components: usize,
) -> Vec<(Vec3, f32)> {
    timeline_active_clips(clips, time, |clip| {
        timeline_parse_vec3_clip(clip, components)
    })
    .into_iter()
    .map(|(clip, weight)| {
        let local = timeline_clip_local_time(clip.start, clip.duration, clip.speed, time);
        (clip.curve.sample(local), weight)
    })
    .collect()
}

/// The `(sampled value, blend weight)` contributions a quaternion (rotation)
/// track posts at `time`. See [`timeline_vec3_contributions`].
fn timeline_quat_contributions(clips: &[acacia_binary::Value], time: f32) -> Vec<(Quat, f32)> {
    timeline_active_clips(clips, time, timeline_parse_quat_clip)
        .into_iter()
        .map(|(clip, weight)| {
            let local = timeline_clip_local_time(clip.start, clip.duration, clip.speed, time);
            (clip.curve.sample(local), weight)
        })
        .collect()
}

/// Weighted-mean accumulator for Vec3 (position/scale) contributions, mirroring
/// the C# `TimelineBlendCoordinator` Vec3 pool (`Sum(v * w) / Sum(w)`).
#[derive(Default)]
struct TimelineVec3Pool {
    sum: Vec3,
    total: f32,
}

impl TimelineVec3Pool {
    fn add(&mut self, value: Vec3, weight: f32) {
        self.sum += value * weight;
        self.total += weight;
    }

    fn value(&self) -> Option<Vec3> {
        (self.total > 0.0).then(|| self.sum / self.total)
    }
}

/// Chained weighted-slerp accumulator for quaternion (rotation) contributions,
/// mirroring the C# `TimelineBlendCoordinator` quaternion pool: each contribution
/// slerps the running result toward it by `w / (accum_w + w)`, in post order.
#[derive(Default)]
struct TimelineQuatPool {
    accum: Quat,
    total: f32,
    seeded: bool,
}

impl TimelineQuatPool {
    fn add(&mut self, value: Quat, weight: f32) {
        if !self.seeded {
            self.accum = value;
            self.total = weight;
            self.seeded = true;
        } else {
            let new_total = self.total + weight;
            // `new_total > 0`: weight-0 contributions are dropped upstream.
            self.accum = self.accum.slerp(value, weight / new_total);
            self.total = new_total;
        }
    }

    fn value(&self) -> Option<Quat> {
        self.seeded.then_some(self.accum)
    }
}

/// The clips of a track active at `time`, read for what entering them does.
fn timeline_entered_clips(
    clips: &[acacia_binary::Value],
    time: f32,
) -> impl Iterator<Item = &acacia_binary::Table> {
    clips
        .iter()
        .filter_map(acacia_binary::Value::as_table)
        .filter(move |clip| {
            let (start, duration, ..) = timeline_sample_clip_timing(clip);
            timeline_clip_is_active(start, duration, time)
        })
}

/// Find (or create, preserving first-seen order) the per-node pool for `node`.
fn timeline_pool_for<'pools, P: Default>(
    pools: &'pools mut Vec<(String, P)>,
    node: &str,
) -> &'pools mut P {
    if let Some(index) = pools.iter().position(|(name, _)| name == node) {
        &mut pools[index].1
    } else {
        pools.push((node.to_string(), P::default()));
        &mut pools.last_mut().expect("just pushed").1
    }
}

fn timeline_pool_vec3(
    pools: &mut Vec<(String, TimelineVec3Pool)>,
    node: &str,
    clips: &[acacia_binary::Value],
    time: f32,
    components: usize,
) {
    let pool = timeline_pool_for(pools, node);
    for (value, weight) in timeline_vec3_contributions(clips, time, components) {
        pool.add(value, weight);
    }
}

fn timeline_push_vec3_edits(
    edits: &mut Vec<TimelineSampleEdit>,
    pools: Vec<(String, TimelineVec3Pool)>,
    value: impl Fn(Vec3) -> TimelineSampleValue,
) {
    for (node, pool) in pools {
        if let Some(sampled) = pool.value() {
            edits.push(TimelineSampleEdit {
                node,
                value: value(sampled),
            });
        }
    }
}

/// What a registered track reports at `time`: one edit for each clip under the
/// playhead whose descriptor samples it.
fn timeline_descriptor_samples(
    descriptor: &dyn TimelineTrackDescriptor,
    track: &acacia_binary::Table,
    clips: &[acacia_binary::Value],
    time: f32,
) -> Vec<TimelineSampleEdit> {
    let text = |table: &acacia_binary::Table, key: &str| {
        table
            .get(key)
            .and_then(acacia_binary::Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    clips
        .iter()
        .filter_map(acacia_binary::Value::as_table)
        .filter_map(|clip| {
            let (start, duration, speed, ..) = timeline_sample_clip_timing(clip);
            if !timeline_clip_is_active(start, duration, time) {
                return None;
            }
            let local_time = timeline_clip_local_time(start, duration, speed, time);
            Some(TimelineSampleEdit {
                node: text(track, "binding"),
                value: TimelineSampleValue::Track {
                    type_name: descriptor.type_name().to_string(),
                    track: text(track, "id"),
                    clip: text(clip, "id"),
                    local_time,
                    value: descriptor.sample_clip(clip, local_time)?,
                },
            })
        })
        .collect()
}

/// Sample every track of a parsed timeline document at `time`. A registered track
/// reports through its descriptor, bound or not, one edit per clip under the
/// playhead, besides what its type previews built in. Transform tracks pool all
/// same-`(node, component)` tracks exactly like the C# runtime's
/// `TimelineBlendCoordinator` -- position/scale take a weighted Vec3 mean, rotation
/// a chained weighted slerp in document (track-then-clip) order -- so two tracks
/// driving the same transform component of one node blend in the preview the way
/// they do at runtime instead of last-write-wins. Yields at most one edit per
/// `(node, component)`. Muted tracks are skipped, and so are built-in tracks
/// without a binding. Activation tracks and entity-enabling control clips set the
/// node's enabled state while a clip of theirs is entered; of several, the last in
/// the document wins, as at runtime. Every other built-in track type drives what
/// only the running game has, so scrubbing does not show it.
pub(in crate::project) fn sample_timeline_table(
    table: &acacia_binary::Table,
    time: f32,
) -> Vec<TimelineSampleEdit> {
    let mut edits = Vec::new();
    let Some(tracks) = table.get("tracks").and_then(acacia_binary::Value::as_array) else {
        return edits;
    };
    let mut positions: Vec<(String, TimelineVec3Pool)> = Vec::new();
    let mut scales: Vec<(String, TimelineVec3Pool)> = Vec::new();
    let mut rotations: Vec<(String, TimelineQuatPool)> = Vec::new();
    let mut positions_2d: Vec<(String, TimelineVec3Pool)> = Vec::new();
    let mut rotations_2d: Vec<(String, TimelineVec3Pool)> = Vec::new();
    let mut scales_2d: Vec<(String, TimelineVec3Pool)> = Vec::new();
    let mut enabled: Vec<(String, bool)> = Vec::new();
    let mut registered = Vec::new();
    for track_value in tracks {
        let Some(track) = track_value.as_table() else {
            continue;
        };
        if track
            .get("muted")
            .and_then(acacia_binary::Value::as_bool)
            .unwrap_or(false)
        {
            continue;
        }
        let Some(clips) = track.get("clips").and_then(acacia_binary::Value::as_array) else {
            continue;
        };
        let type_name = track
            .get("type")
            .and_then(acacia_binary::Value::as_str)
            .unwrap_or_default();
        if let Some(descriptor) = timeline_track_descriptor(type_name) {
            registered.extend(timeline_descriptor_samples(
                descriptor.as_ref(),
                track,
                clips,
                time,
            ));
        }
        let Some(node) = track.get("binding").and_then(acacia_binary::Value::as_str) else {
            continue;
        };
        match type_name {
            "TransformPosition" => timeline_pool_vec3(&mut positions, node, clips, time, 3),
            "TransformScale" => timeline_pool_vec3(&mut scales, node, clips, time, 3),
            "Transform2DPosition" => timeline_pool_vec3(&mut positions_2d, node, clips, time, 2),
            "Transform2DRotation" => timeline_pool_vec3(&mut rotations_2d, node, clips, time, 1),
            "Transform2DScale" => timeline_pool_vec3(&mut scales_2d, node, clips, time, 2),
            "TransformRotation" => {
                let pool = timeline_pool_for(&mut rotations, node);
                for (value, weight) in timeline_quat_contributions(clips, time) {
                    pool.add(value, weight);
                }
            }
            "Activation" => {
                for clip in timeline_entered_clips(clips, time) {
                    let active = clip
                        .get("active_when_in_clip")
                        .and_then(acacia_binary::Value::as_bool)
                        .unwrap_or(true);
                    enabled.push((node.to_string(), active));
                }
            }
            "Control" => {
                for clip in timeline_entered_clips(clips, time) {
                    let mode = clip.get("mode").and_then(acacia_binary::Value::as_str);
                    let target = clip.get("binding").and_then(acacia_binary::Value::as_str);
                    if let (Some("EnableEntity"), Some(target)) = (mode, target) {
                        enabled.push((target.to_string(), true));
                    }
                }
            }
            _ => {}
        }
    }
    timeline_push_vec3_edits(&mut edits, positions, |value| {
        TimelineSampleValue::Position(value.to_array())
    });
    timeline_push_vec3_edits(&mut edits, scales, |value| {
        TimelineSampleValue::Scale(value.to_array())
    });
    timeline_push_vec3_edits(&mut edits, positions_2d, |value| {
        TimelineSampleValue::Position2D([value.x, value.y])
    });
    timeline_push_vec3_edits(&mut edits, rotations_2d, |value| {
        TimelineSampleValue::Rotation2D(value.x)
    });
    timeline_push_vec3_edits(&mut edits, scales_2d, |value| {
        TimelineSampleValue::Scale2D([value.x, value.y])
    });
    edits.extend(
        enabled
            .into_iter()
            .map(|(node, enabled)| TimelineSampleEdit {
                node,
                value: TimelineSampleValue::Enabled(enabled),
            }),
    );
    for (node, pool) in rotations {
        if let Some(value) = pool.value() {
            edits.push(TimelineSampleEdit {
                node,
                value: TimelineSampleValue::Rotation(value.to_array()),
            });
        }
    }
    edits.extend(registered);
    edits
}

/// Sample the currently selected timeline asset at scrub time `time` (seconds),
/// returning the edits its tracks produce. Returns an empty vector when
/// the selection is not a timeline `.acaciadata` or cannot be read. Read-only:
/// it never mutates the editor state or the asset file.
pub(crate) fn sample_selected_timeline(state: &EditorState, time: f32) -> Vec<TimelineSampleEdit> {
    let Some(asset) = state.selected_asset() else {
        return Vec::new();
    };
    let Ok(project_dir) = open_project_dir_from_state(state) else {
        return Vec::new();
    };
    let Some((type_header, table)) = read_data_document(&project_dir, &asset.path) else {
        return Vec::new();
    };
    if !is_timeline_type(&type_header) {
        return Vec::new();
    }
    sample_timeline_table(&table, time)
}

/// Fold sampled timeline values onto an authoring scene so the viewport can show
/// the scrubbed pose without mutating editor state. Each edit patches only its
/// own transform component (a position track leaves rotation/scale alone), so two
/// tracks driving different components of the same node compose; same-component
/// tracks are already weight-blended into one edit upstream by
/// [`sample_timeline_table`], so each `(node, component)` is patched once. Mirrors
/// the unique-name safety of
/// [`crate::session::overlay_live_transforms`]: a value is only applied to a node
/// whose name is unique in the scene AND that already carries the transform the
/// value is for, so an ambiguous binding never moves the wrong node and a
/// transform is never forced onto a node of another dimension.
pub(crate) fn apply_timeline_sample(scene: &mut NodeFile, edits: &[TimelineSampleEdit]) {
    if edits.is_empty() {
        return;
    }
    let mut name_counts: HashMap<&str, usize> = HashMap::new();
    for node in &scene.nodes {
        *name_counts.entry(&*node.name).or_insert(0) += 1;
    }
    // Owned copy so the count lookup does not borrow `scene` across the mutation.
    let unique: HashMap<String, ()> = name_counts
        .iter()
        .filter(|(_, count)| **count == 1)
        .map(|(name, _)| ((*name).to_string(), ()))
        .collect();
    for node in &mut scene.nodes {
        if !unique.contains_key(&*node.name) {
            continue;
        }
        for edit in edits {
            if *edit.node != *node.name {
                continue;
            }
            let (d3, d2) = (node.transform_3d.as_mut(), node.transform_2d.as_mut());
            match (&edit.value, d3, d2) {
                (TimelineSampleValue::Position(value), Some(transform), _) => {
                    transform.position = *value;
                }
                (TimelineSampleValue::Rotation(value), Some(transform), _) => {
                    transform.rotation = *value;
                }
                (TimelineSampleValue::Scale(value), Some(transform), _) => {
                    transform.scale = *value;
                }
                (TimelineSampleValue::Position2D(value), _, Some(transform)) => {
                    transform.position = *value;
                }
                (TimelineSampleValue::Rotation2D(value), _, Some(transform)) => {
                    transform.rotation = *value;
                }
                (TimelineSampleValue::Scale2D(value), _, Some(transform)) => {
                    transform.scale = *value;
                }
                (TimelineSampleValue::Enabled(value), ..) => {
                    normalize_active_components(&mut node.components, *value);
                }
                _ => {}
            }
        }
    }
}

use acacia_editor::state::{AnimationPanelView, EditorPanelSnapshot};
use slint::SharedString;

use super::{vec_model, PanelSurfaces};
use crate::{
    AnimationContract, AnimationKeyRow, AnimationLaneRow, TimelineClipRow, TimelineTrackRow,
};

/// Mirror the selected timeline into the Timeline panel models. `timeline_panel`
/// is `Some` only when the active asset selection is a timeline `.acaciadata`;
/// otherwise the panel shows its empty state. Refreshed on selection/asset
/// changes (the Inspector and Assets hints) so the panel tracks the selection.
pub(super) fn set_timeline(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let timeline = surfaces.timeline();
    let Some(view) = snapshot.timeline_panel.as_ref() else {
        timeline.set_timeline_has_selection(false);
        timeline.set_timeline_asset_name(SharedString::new());
        timeline.set_timeline_context_label(SharedString::new());
        timeline.set_timeline_status_label(SharedString::new());
        timeline.set_timeline_editable(false);
        timeline.set_timeline_playback_enabled(false);
        timeline.set_timeline_duration_s(0.0);
        timeline.set_timeline_track_rows(vec_model(Vec::<TimelineTrackRow>::new()));
        timeline.set_timeline_clip_rows(vec_model(Vec::<TimelineClipRow>::new()));
        timeline.set_timeline_ruler_ticks(vec_model(Vec::<f32>::new()));
        return;
    };
    timeline.set_timeline_has_selection(true);
    timeline.set_timeline_asset_name(SharedString::from(view.asset_name.as_str()));
    timeline.set_timeline_context_label(SharedString::from(view.context_label.as_str()));
    timeline.set_timeline_status_label(SharedString::from(view.status_label.as_str()));
    timeline.set_timeline_editable(view.editable);
    timeline.set_timeline_playback_enabled(view.playback_enabled);
    timeline.set_timeline_duration_s(view.duration);
    timeline.set_timeline_ruler_ticks(vec_model(timeline_ruler_ticks(view.duration)));
    let track_rows: Vec<TimelineTrackRow> = view
        .tracks
        .iter()
        .map(|track| TimelineTrackRow {
            track_id: SharedString::from(track.id.as_str()),
            name: SharedString::from(track.name.as_str()),
            type_name: SharedString::from(track.type_name.as_str()),
            binding_label: SharedString::from(track.binding_label.as_str()),
            muted: track.muted,
            locked: track.locked,
            clip_count: track.clip_count as i32,
        })
        .collect();
    let clip_rows: Vec<TimelineClipRow> = view
        .clips
        .iter()
        .map(|clip| TimelineClipRow {
            clip_id: SharedString::from(clip.id.as_str()),
            track_id: SharedString::from(clip.track_id.as_str()),
            start_s: clip.start,
            duration_s: clip.duration,
            lane_index: view
                .tracks
                .iter()
                .position(|track| track.id == clip.track_id)
                .map_or(-1, |index| index as i32),
        })
        .collect();
    timeline.set_timeline_track_rows(vec_model(track_rows));
    timeline.set_timeline_clip_rows(vec_model(clip_rows));
}

/// Mirror the selected animation clip into the Animation panel models. Animation
/// clips are not Timeline assets and must never be represented as empty Timeline
/// sequences.
pub(super) fn set_animation(surfaces: &PanelSurfaces, snapshot: &EditorPanelSnapshot) {
    let animation = surfaces.animation();
    let Some(view) = snapshot.animation_panel.as_ref() else {
        animation.set_animation_has_selection(false);
        animation.set_animation_asset_name(SharedString::new());
        animation.set_animation_context_label(SharedString::new());
        animation.set_animation_status_label(SharedString::new());
        animation.set_animation_clip_kind(SharedString::new());
        animation.set_animation_editable(false);
        animation.set_animation_duration_s(0.0);
        animation.set_animation_frame_duration_s(0.0);
        animation.set_animation_sample_rate(0.0);
        animation.set_animation_loop_mode(SharedString::new());
        animation.set_animation_repeat_count(SharedString::new());
        animation.set_animation_direction(SharedString::new());
        animation.set_animation_key_count(0);
        animation.set_animation_lane_rows(vec_model(Vec::<AnimationLaneRow>::new()));
        animation.set_animation_key_rows(vec_model(Vec::<AnimationKeyRow>::new()));
        animation.set_animation_selected_key_index(-1);
        clear_animation_selected_key(animation);
        return;
    };

    animation.set_animation_has_selection(true);
    animation.set_animation_asset_name(SharedString::from(view.asset_name.as_str()));
    animation.set_animation_context_label(SharedString::from(view.context_label.as_str()));
    animation.set_animation_status_label(SharedString::from(view.status_label.as_str()));
    animation.set_animation_clip_kind(SharedString::from(view.clip_kind.as_str()));
    animation.set_animation_editable(view.editable);
    animation.set_animation_duration_s(view.duration);
    animation.set_animation_frame_duration_s(view.frame_duration);
    animation.set_animation_sample_rate(view.sample_rate);
    animation.set_animation_loop_mode(SharedString::from(view.loop_mode.as_str()));
    animation.set_animation_repeat_count(SharedString::from(view.repeat_count.as_str()));
    animation.set_animation_direction(SharedString::from(view.direction.as_str()));
    let (lane_rows, key_rows) = animation_rows(view);
    let requested = animation.get_animation_selected_key_index();
    let selected = animation_selected_key_index(&key_rows, requested);
    animation.set_animation_key_count(key_rows.len() as i32);
    animation.set_animation_selected_key_index(selected);
    set_animation_selected_key(animation, &key_rows, selected);
    animation.set_animation_lane_rows(vec_model(lane_rows));
    animation.set_animation_key_rows(vec_model(key_rows));
}

pub(super) fn animation_rows(
    view: &AnimationPanelView,
) -> (Vec<AnimationLaneRow>, Vec<AnimationKeyRow>) {
    let lane_rows = view
        .lanes
        .iter()
        .map(|lane| AnimationLaneRow {
            index: lane.index as i32,
            lane_id: SharedString::from(lane.id.as_str()),
            group: SharedString::from(lane.group.as_str()),
            name: SharedString::from(lane.name.as_str()),
            value_kind: SharedString::from(lane.value_kind.as_str()),
            summary: SharedString::from(lane.summary.as_str()),
            key_count: lane.keys.len() as i32,
        })
        .collect::<Vec<_>>();
    let key_rows = view
        .lanes
        .iter()
        .flat_map(|lane| lane.keys.iter().map(move |key| (lane.index as i32, key)))
        .enumerate()
        .map(|(index, (lane_index, key))| AnimationKeyRow {
            index: index as i32,
            lane_index,
            label: SharedString::from(key.label.as_str()),
            value: SharedString::from(key.value.as_str()),
            source: SharedString::from(key.source.as_str()),
            time_s: key.time,
            duration_s: key.duration,
        })
        .collect::<Vec<_>>();
    (lane_rows, key_rows)
}

pub(super) fn animation_selected_key_index(key_rows: &[AnimationKeyRow], requested: i32) -> i32 {
    if key_rows.iter().any(|key| key.index == requested) {
        requested
    } else {
        key_rows.first().map_or(-1, |key| key.index)
    }
}

fn set_animation_selected_key(
    animation: &AnimationContract,
    key_rows: &[AnimationKeyRow],
    selected: i32,
) {
    let Some(key) = animation_selected_key(key_rows, selected) else {
        clear_animation_selected_key(animation);
        return;
    };
    animation.set_animation_selected_key_label(key.label.clone());
    animation.set_animation_selected_key_value(key.value.clone());
    animation.set_animation_selected_key_source(key.source.clone());
    animation.set_animation_selected_key_time_s(key.time_s);
    animation.set_animation_selected_key_duration_s(key.duration_s);
}

pub(super) fn animation_selected_key(
    key_rows: &[AnimationKeyRow],
    selected: i32,
) -> Option<&AnimationKeyRow> {
    key_rows.iter().find(|key| key.index == selected)
}

fn clear_animation_selected_key(animation: &AnimationContract) {
    animation.set_animation_selected_key_label(SharedString::new());
    animation.set_animation_selected_key_value(SharedString::new());
    animation.set_animation_selected_key_source(SharedString::new());
    animation.set_animation_selected_key_time_s(0.0);
    animation.set_animation_selected_key_duration_s(0.0);
}

/// "Nice" ruler tick positions (in seconds) spanning `[0, duration]`. Picks the
/// smallest step from a fixed 1-2-5 ladder that yields at most ~10 ticks, so the
/// time axis stays legible across short and long timelines. Always includes 0;
/// a non-positive duration yields just `[0.0]`.
pub(super) fn timeline_ruler_ticks(duration: f32) -> Vec<f32> {
    if duration.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return vec![0.0];
    }
    const STEPS: [f32; 12] = [
        0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 120.0, 300.0, 600.0,
    ];
    let target = duration / 10.0;
    let step = STEPS
        .iter()
        .copied()
        .find(|&candidate| candidate >= target)
        .unwrap_or(600.0);
    let count = (duration / step).floor() as i32;
    (0..=count).map(|index| index as f32 * step).collect()
}

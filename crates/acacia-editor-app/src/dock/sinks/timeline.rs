use acacia_editor::presentation::animation::{animation_keys, AnimationSelection};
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
    sync_timeline_selection(timeline, &snapshot.timeline_selection);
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
    timeline.set_timeline_ruler_ticks(vec_model(acacia_ui_controls::ruler_ticks(view.duration)));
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
            start_s: clip.start as f32,
            duration_s: clip.duration as f32,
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
    sync_animation_selection(animation, &snapshot.animation_selection);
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
    animation.set_animation_key_count(key_rows.len() as i32);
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
    let key_rows = animation_keys(view)
        .map(|key| AnimationKeyRow {
            index: key.index as i32,
            lane_index: key.lane_index as i32,
            label: key.label.into(),
            value: key.value.into(),
            source: key.source.into(),
            time_s: key.time,
            duration_s: key.duration,
        })
        .collect::<Vec<_>>();
    (lane_rows, key_rows)
}

pub fn sync_animation_selection(animation: &AnimationContract<'_>, selection: &AnimationSelection) {
    animation.set_animation_sample_rate_stamp(selection.sample_rate_stamp.as_str().into());
    animation.set_animation_duration_stamp(selection.duration_stamp.as_str().into());
    animation.set_animation_sample_rate_editable(selection.sample_rate_editable);
    animation.set_animation_key_duration_editable(selection.key_duration_editable);
    animation.set_animation_playhead_s(selection.playhead);
    let key = selection.selected.as_ref();
    animation.set_animation_selected_key_index(key.map_or(-1, |key| key.index as i32));
    animation.set_animation_selected_key_label(key.map_or("", |key| key.label.as_str()).into());
    animation.set_animation_selected_key_value(key.map_or("", |key| key.value.as_str()).into());
    animation.set_animation_selected_key_source(key.map_or("", |key| key.source.as_str()).into());
    animation.set_animation_selected_key_time_s(key.map_or(0.0, |key| key.time));
    animation.set_animation_selected_key_duration_s(key.map_or(0.0, |key| key.duration));
}

pub fn sync_timeline_selection(
    timeline: &crate::TimelineContract<'_>,
    selection: &acacia_editor::presentation::timeline::TimelineSelection,
) {
    timeline.set_timeline_selected_track_id(selection.track.as_str().into());
    timeline.set_timeline_selected_clip_id(selection.clip.as_str().into());
    timeline.set_timeline_playhead_s(selection.playhead);
    timeline.set_timeline_can_add_clip(selection.can_add_clip);
    timeline.set_timeline_can_remove_clip(selection.can_remove_clip);
    let drag = selection.drag.as_ref();
    timeline.set_timeline_drag_active(drag.is_some());
    timeline.set_timeline_drag_track_id(drag.map_or("", |drag| drag.track.as_str()).into());
    timeline.set_timeline_drag_clip_id(drag.map_or("", |drag| drag.clip.as_str()).into());
    timeline.set_timeline_drag_start_s(drag.map_or(0.0, |drag| drag.range.start as f32));
    timeline.set_timeline_drag_duration_s(drag.map_or(0.0, |drag| drag.range.duration as f32));
}

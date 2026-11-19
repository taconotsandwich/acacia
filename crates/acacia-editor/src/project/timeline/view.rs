use std::path::Path;

use crate::state::{
    AssetEntry, EditorState, InspectorField, TimelineClipView, TimelinePanelView, TimelineTrackView,
};

use super::defaults::timeline_scene_nodes;
use super::fields::{
    TimelineChoices, TimelineSceneNodes, clip_field_views, clip_key_views, marker_views,
    slot_views, track_field_views,
};
use super::schema::track_schema;

use super::super::paths::open_project_dir_from_state;
use super::super::{is_timeline_type, read_data_document};
use super::{timeline_number, timeline_number_f64};

/// Parse the `[[tracks]]` structure out of a timeline `.acaciadata` document
/// table into flat track and clip lists (clips carry their lane's track id). Each
/// track reads `id`/`name`/`type`/`muted`/`locked`; each clip reads
/// `id`/`start`/`duration`. Shared by the Timeline inspector counts and the
/// Timeline panel view so both see exactly the same structure.
pub(in crate::project) fn parse_timeline_tracks(
    table: &acacia_binary::Table,
) -> (Vec<TimelineTrackView>, Vec<TimelineClipView>) {
    let nodes = TimelineSceneNodes::default();
    parse_tracks_with(
        table,
        &TimelineChoices {
            slots: slot_views(table),
            nodes: &nodes,
        },
    )
}

fn parse_tracks_with(
    table: &acacia_binary::Table,
    choices: &TimelineChoices,
) -> (Vec<TimelineTrackView>, Vec<TimelineClipView>) {
    let mut tracks = Vec::new();
    let mut clips = Vec::new();
    let Some(track_items) = table.get("tracks").and_then(acacia_binary::Value::as_array) else {
        return (tracks, clips);
    };
    for (index, track_value) in track_items.iter().enumerate() {
        let Some(track) = track_value.as_table() else {
            continue;
        };
        let id = track
            .get("id")
            .and_then(acacia_binary::Value::as_str)
            .unwrap_or_default()
            .to_string();
        // A track that omits its id still needs a stable lane key for its clips.
        let lane_id = if id.is_empty() {
            format!("track-{index}")
        } else {
            id
        };
        // Count only clips we actually surface (table entries), so the gutter
        // badge agrees with the clip list and the inspector's "Clips" total even
        // when a hand-edited document mixes non-table junk into the `clips` array.
        let clips_before = clips.len();
        let track_type = track
            .get("type")
            .and_then(acacia_binary::Value::as_str)
            .unwrap_or_default();
        let schema = track_schema(track_type);
        if let Some(items) = track.get("clips").and_then(acacia_binary::Value::as_array) {
            for clip_value in items {
                let Some(clip) = clip_value.as_table() else {
                    continue;
                };
                let (keys, discrete) = clip_key_views(clip);
                clips.push(TimelineClipView {
                    fields: clip_field_views(track_type, clip, discrete, choices),
                    keys,
                    discrete,
                    curve: schema.curve,
                    speed: clip
                        .get("speed")
                        .map_or(1.0, |speed| timeline_number_f64(Some(speed))),
                    id: clip
                        .get("id")
                        .and_then(acacia_binary::Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    track_id: lane_id.clone(),
                    start: timeline_number_f64(clip.get("start")),
                    duration: timeline_number_f64(clip.get("duration")),
                });
            }
        }
        tracks.push(TimelineTrackView {
            fields: track_field_views(track_type, track, choices),
            id: lane_id,
            name: track
                .get("name")
                .and_then(acacia_binary::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            type_name: track
                .get("type")
                .and_then(acacia_binary::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            binding: track
                .get("binding")
                .and_then(acacia_binary::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            binding_label: track
                .get("binding")
                .and_then(acacia_binary::Value::as_str)
                .filter(|binding| !binding.trim().is_empty())
                .map_or_else(
                    || "Unbound".to_string(),
                    |binding| format!("Bound: {binding}"),
                ),
            muted: track
                .get("muted")
                .and_then(acacia_binary::Value::as_bool)
                .unwrap_or(false),
            locked: track
                .get("locked")
                .and_then(acacia_binary::Value::as_bool)
                .unwrap_or(false),
            clip_count: clips.len() - clips_before,
        });
    }
    (tracks, clips)
}

/// Build the read-only "Timeline" inspector section for a timeline `.acaciadata`
/// (an editable `duration` row plus track/clip/marker/group counts). The fields
/// live at the top level of the data envelope, beside the `type = "TimelineAsset"`
/// header. Returns no rows for any non-timeline asset so the generic Asset/Data
/// sections own those.
pub(in crate::project) fn timeline_inspector_fields(
    project_dir: &Path,
    registry_path: &str,
) -> Vec<InspectorField> {
    let Some((type_header, table)) = read_data_document(project_dir, registry_path) else {
        return Vec::new();
    };
    if !is_timeline_type(&type_header) {
        return Vec::new();
    }

    let duration = timeline_number_f64(table.get("duration"));
    let (tracks, clips) = parse_timeline_tracks(&table);
    let markers = table
        .get("markers")
        .and_then(acacia_binary::Value::as_array)
        .map_or(0, Vec::len);
    let groups = table
        .get("groups")
        .and_then(acacia_binary::Value::as_array)
        .map_or(0, Vec::len);

    let mut duration_row = InspectorField::new("Timeline", "Duration", duration.to_string());
    duration_row.editable = true;
    duration_row.field_key = "duration".to_string();
    duration_row.editor_kind = "text".to_string();

    vec![
        InspectorField::new("Timeline", "Status", "Ready"),
        duration_row,
        InspectorField::new("Timeline", "Tracks", tracks.len().to_string()),
        InspectorField::new("Timeline", "Clips", clips.len().to_string()),
        InspectorField::new("Timeline", "Markers", markers.to_string()),
        InspectorField::new("Timeline", "Groups", groups.to_string()),
    ]
}

fn selected_timeline_asset_view(
    asset: &AssetEntry,
    project_dir: &Path,
    nodes: &TimelineSceneNodes,
) -> Option<TimelinePanelView> {
    let (type_header, table) = read_data_document(project_dir, &asset.path)?;
    if !is_timeline_type(&type_header) {
        return None;
    }
    let choices = TimelineChoices {
        slots: slot_views(&table),
        nodes,
    };
    let (tracks, clips) = parse_tracks_with(&table, &choices);
    Some(TimelinePanelView {
        markers: marker_views(&table, &choices),
        asset_id: asset.id.clone(),
        asset_name: asset.name.clone(),
        context_label: "Timeline Asset".to_string(),
        status_label: "Editable timeline asset".to_string(),
        editable: true,
        playback_enabled: true,
        duration: timeline_number(table.get("duration")),
        tracks,
        clips,
    })
}

/// Parse the active asset selection into a [`TimelinePanelView`] when it is a
/// timeline asset. Returns `None` for any other selection (no asset, an unrelated
/// asset, an animation clip, or an unreadable file), in which case the Timeline
/// panel shows its empty state. Called by the session snapshot.
pub(crate) fn selected_timeline_view(state: &EditorState) -> Option<TimelinePanelView> {
    let asset = state.selected_asset()?;
    let project_dir = open_project_dir_from_state(state).ok()?;
    selected_timeline_asset_view(asset, &project_dir, &timeline_scene_nodes(state))
}

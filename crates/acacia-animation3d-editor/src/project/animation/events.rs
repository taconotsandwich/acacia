use super::view::timeline_number;
use acacia_editor::state::{AnimationKeyView, AnimationLaneView};

pub(super) fn push_authored_event_lanes(
    lanes: &mut Vec<AnimationLaneView>,
    table: &acacia_binary::Table,
) {
    let events = |field: &str| {
        let events = table.get(field).and_then(acacia_binary::Value::as_array);
        let events = events.into_iter().flatten();
        events.filter_map(|event| event.as_table())
    };
    let name = |event: &acacia_binary::Table| {
        let name = event.get("name").and_then(acacia_binary::Value::as_str);
        name.unwrap_or_default().to_string()
    };
    let tags = events("tags")
        .map(|tag| {
            let start = timeline_number(tag.get("start_time"));
            (name(tag), start, timeline_number(tag.get("end_time")))
        })
        .collect();
    let markers = events("sync_markers")
        .map(|marker| (name(marker), timeline_number(marker.get("time"))))
        .collect();
    push_event_lanes(lanes, tags, markers);
}

/// A clip's tags and sync markers as read-only lanes, each event one key.
pub(in crate::project) fn push_event_lanes(
    lanes: &mut Vec<AnimationLaneView>,
    tags: Vec<(String, f32, f32)>,
    markers: Vec<(String, f32)>,
) {
    let tags = tags
        .into_iter()
        .map(|(name, start, end)| (name, start, (end - start).max(0.0)))
        .collect();
    let markers = markers
        .into_iter()
        .map(|(name, time)| (name, time, 0.0))
        .collect();
    push_lane(lanes, "tags", "Tags", "AnimationTag", tags);
    push_lane(lanes, "sync-markers", "Sync Markers", "SyncMarker", markers);
}

fn push_lane(
    lanes: &mut Vec<AnimationLaneView>,
    id: &str,
    name: &str,
    kind: &str,
    events: Vec<(String, f32, f32)>,
) {
    if events.is_empty() {
        return;
    }
    let index = lanes.len();
    let keys: Vec<_> = events
        .into_iter()
        .enumerate()
        .map(|(key, (event, time, duration))| AnimationKeyView {
            index: key,
            lane_index: index,
            label: event.clone(),
            value: event,
            source: format!("{id}[{key}]"),
            time,
            duration,
            problem: String::new(),
            sprite_asset: String::new(),
        })
        .collect();
    lanes.push(AnimationLaneView {
        index,
        id: id.to_string(),
        group: "Events".to_string(),
        name: name.to_string(),
        value_kind: kind.to_string(),
        summary: format!("{} events", keys.len()),
        interpolation: String::new(),
        keys,
    });
}

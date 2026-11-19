use super::*;
use crate::state::{AnimationLaneView, EditorState};

fn animation_key(
    index: usize,
    lane_index: usize,
    label: &str,
    value: &str,
    time: f32,
) -> AnimationKeyView {
    AnimationKeyView {
        index,
        lane_index,
        label: label.to_string(),
        value: value.to_string(),
        source: format!("sprites/goblin.png#sprite/{value}"),
        time,
        duration: 0.125,
        problem: String::new(),
        sprite_asset: String::new(),
    }
}

fn animation_lane(
    index: usize,
    id: &str,
    group: &str,
    name: &str,
    value_kind: &str,
    keys: Vec<AnimationKeyView>,
) -> AnimationLaneView {
    AnimationLaneView {
        index,
        id: id.to_string(),
        group: group.to_string(),
        name: name.to_string(),
        value_kind: value_kind.to_string(),
        summary: format!("{} keys", keys.len()),
        interpolation: "Linear".to_string(),
        keys,
    }
}

fn animation_panel(lanes: Vec<AnimationLaneView>) -> AnimationPanelView {
    AnimationPanelView {
        asset_id: "clip-id".to_string(),
        asset_name: "goblin__idle_down.acaciadata".to_string(),
        context_label: "Animator2D: goblin_24153".to_string(),
        status_label: "2 keys | 8 Hz".to_string(),
        clip_kind: "acacia.animation2d.spriteanimationclip".to_string(),
        editable: true,
        duration: 0.25,
        frame_duration: 0.125,
        sample_rate: 8.0,
        repeat_count: "0".to_string(),
        loop_mode: String::new(),
        direction: "Forward".to_string(),
        lanes,
        problems: Vec::new(),
    }
}

fn snapshot() -> EditorPanelSnapshot {
    let mut snapshot = EditorState::default().snapshot();
    snapshot.project_path = "/tmp/animation-project".into();
    snapshot.animation_panel = Some(animation_panel(vec![
        animation_lane(
            0,
            "sprite",
            "SpriteRenderer",
            "Sprite",
            "AssetRef<Sprite>",
            vec![
                animation_key(0, 0, "Frame 0", "idle_down_0", 0.0),
                animation_key(1, 0, "Frame 1", "idle_down_1", 0.125),
            ],
        ),
        animation_lane(
            1,
            "color",
            "SpriteRenderer",
            "Tint",
            "Color",
            vec![animation_key(0, 1, "Key 0", "white", 0.0)],
        ),
    ]));
    snapshot
}

#[test]
fn animation_keys_flatten_lanes_with_distinct_selection_indices() {
    let snapshot = snapshot();
    let keys = animation_keys(snapshot.animation_panel.as_ref().unwrap()).collect::<Vec<_>>();
    assert_eq!(
        keys.iter()
            .map(|key| (key.index, key.lane_index))
            .collect::<Vec<_>>(),
        vec![(0, 0), (1, 0), (2, 1)]
    );
    assert_eq!(keys[0].label, "Frame 0");
    assert_eq!(keys[0].source, "sprites/goblin.png#sprite/idle_down_0");
    assert_eq!(keys[1].time, 0.125);
    assert_eq!(keys[1].duration, 0.125);
    assert_eq!(keys[2].value, "white");
}

#[test]
fn key_selection_and_scrubbing_are_shared_and_survive_refresh() {
    let snapshot = snapshot();
    let view = AnimationView::default();
    assert_eq!(view.project(&snapshot).selected.unwrap().index, 0);
    let selected = view.select(&snapshot, 1);
    assert_eq!(selected.selected.as_ref().unwrap().label, "Frame 1");
    assert_eq!(selected.playhead, 0.125);
    assert_eq!(view.project(&snapshot), selected);
    assert_eq!(view.scrub(&snapshot, 20.0).playhead, 0.25);
    assert_eq!(view.scrub(&snapshot, f32::NAN).playhead, 0.25);
    assert_eq!(view.scrub(&snapshot, -1.0).playhead, 0.0);
    assert_eq!(view.project(&snapshot).selected.unwrap().index, 1);
}

#[test]
fn changing_documents_with_equal_names_resets_selection_and_edit_identity() {
    let mut snapshot = snapshot();
    let view = AnimationView::default();
    let original = view.select(&snapshot, 1);
    snapshot.animation_panel.as_mut().unwrap().asset_id = "second-clip".into();
    let second = view.project(&snapshot);
    assert_eq!(second.selected.as_ref().unwrap().index, 0);
    assert_eq!(second.playhead, 0.0);
    assert_ne!(original.sample_rate_stamp, second.sample_rate_stamp);
    assert_ne!(original.duration_stamp, second.duration_stamp);
    view.select(&snapshot, 1);
    snapshot.project_path = "/tmp/different-project".into();
    let other_project = view.project(&snapshot);
    assert_ne!(second.context, other_project.context);
    assert_eq!(other_project.selected.unwrap().index, 0);
    snapshot.animation_panel = None;
    assert_eq!(view.project(&snapshot), AnimationSelection::default());
}

#[test]
fn missing_keys_clear_details_and_read_only_contexts_disable_edits() {
    let mut snapshot = snapshot();
    let view = AnimationView::default();
    let original = view.select(&snapshot, 1);
    snapshot.animation_panel.as_mut().unwrap().lanes[0].keys[1].duration = 0.2;
    assert_ne!(
        original.duration_stamp,
        view.project(&snapshot).duration_stamp
    );
    let panel = snapshot.animation_panel.as_mut().unwrap();
    panel.editable = false;
    panel.lanes.iter_mut().for_each(|lane| lane.keys.clear());
    let selected = view.project(&snapshot);
    assert!(selected.selected.is_none());
    assert!(selected.duration_stamp.is_empty());
    assert!(!selected.key_duration_editable && !selected.sample_rate_editable);
    assert_eq!(snapshot.animation_panel.unwrap().lanes.len(), 2);
}

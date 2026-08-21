use super::*;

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
        keys,
    }
}

fn animation_panel(lanes: Vec<AnimationLaneView>) -> AnimationPanelView {
    AnimationPanelView {
        asset_id: "clip-id".to_string(),
        asset_name: "goblin__idle_down.acaciadata".to_string(),
        context_label: "Animator2D: goblin_24153".to_string(),
        status_label: "2 keys | 8 Hz".to_string(),
        clip_kind: "acacia.animation2d.animationclip2d".to_string(),
        editable: true,
        duration: 0.25,
        frame_duration: 0.125,
        sample_rate: 8.0,
        repeat_count: "0".to_string(),
        loop_mode: String::new(),
        direction: "Forward".to_string(),
        lanes,
    }
}

#[test]
fn animation_rows_flatten_lanes_and_keys_for_panel_rendering() {
    let view = animation_panel(vec![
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
    ]);

    let (lanes, keys) = animation_rows(&view);

    assert_eq!(lanes.len(), 2);
    assert_eq!(lanes[0].index, 0);
    assert_eq!(lanes[0].lane_id.as_str(), "sprite");
    assert_eq!(lanes[0].group.as_str(), "SpriteRenderer");
    assert_eq!(lanes[0].name.as_str(), "Sprite");
    assert_eq!(lanes[0].value_kind.as_str(), "AssetRef<Sprite>");
    assert_eq!(lanes[0].key_count, 2);
    assert_eq!(lanes[1].lane_id.as_str(), "color");
    assert_eq!(lanes[1].key_count, 1);

    assert_eq!(keys.len(), 3);
    assert_eq!(keys[0].index, 0);
    assert_eq!(keys[0].lane_index, 0);
    assert_eq!(keys[0].label.as_str(), "Frame 0");
    assert_eq!(keys[0].value.as_str(), "idle_down_0");
    assert_eq!(
        keys[0].source.as_str(),
        "sprites/goblin.png#sprite/idle_down_0"
    );
    assert_eq!(keys[1].index, 1);
    assert_eq!(keys[1].lane_index, 0);
    assert_eq!(keys[1].time_s, 0.125);
    assert_eq!(keys[1].duration_s, 0.125);
    assert_eq!(keys[2].index, 2);
    assert_eq!(keys[2].lane_index, 1);
    assert_eq!(keys[2].value.as_str(), "white");
}

#[test]
fn animation_rows_keep_zero_key_lanes_without_stale_key_selection() {
    let view = animation_panel(vec![
        animation_lane(0, "bones", "Skeleton", "Bone Tracks", "Summary", Vec::new()),
        animation_lane(1, "morphs", "Curves", "Morph Tracks", "Summary", Vec::new()),
    ]);

    let (lanes, keys) = animation_rows(&view);

    assert_eq!(lanes.len(), 2);
    assert_eq!(lanes[0].key_count, 0);
    assert_eq!(lanes[1].key_count, 0);
    assert!(keys.is_empty());
    assert_eq!(animation_selected_key_index(&keys, 4), -1);
    assert!(animation_selected_key(&keys, 4).is_none());
}

#[test]
fn animation_selected_key_index_preserves_valid_selection_or_selects_first_key() {
    let view = animation_panel(vec![animation_lane(
        0,
        "sprite",
        "SpriteRenderer",
        "Sprite",
        "AssetRef<Sprite>",
        vec![
            animation_key(0, 0, "Frame 0", "idle_down_0", 0.0),
            animation_key(1, 0, "Frame 1", "idle_down_1", 0.125),
        ],
    )]);
    let (_lanes, keys) = animation_rows(&view);

    assert_eq!(animation_selected_key_index(&keys, 1), 1);
    assert_eq!(
        animation_selected_key(&keys, 1)
            .expect("selected key detail")
            .label
            .as_str(),
        "Frame 1"
    );
    assert_eq!(animation_selected_key_index(&keys, 99), 0);
    assert!(animation_selected_key(&keys, 99).is_none());
}

#[test]
fn animation_panel_key_click_wires_selected_key_detail_and_playhead() {
    let src = include_str!("../../../../ui/panels/animation.slint");
    let key_touch = src
        .find("key-touch := TouchArea")
        .expect("Animation panel must keep a key-marker TouchArea");
    let branch = &src[key_touch..];
    let clicked = branch
        .find("clicked => {")
        .expect("key-marker TouchArea must handle clicks");
    let body = &branch[clicked..];

    for token in [
        "AnimationContract.animation-selected-key-index = key.index;",
        "AnimationContract.animation-selected-key-label = key.label;",
        "AnimationContract.animation-selected-key-value = key.value;",
        "AnimationContract.animation-selected-key-source = key.source;",
        "AnimationContract.animation-selected-key-time-s = key.time-s;",
        "AnimationContract.animation-selected-key-duration-s = key.duration-s;",
        "AnimationContract.animation-playhead-s = key.time-s;",
    ] {
        assert!(
            body.contains(token),
            "key click handler must update `{token}`"
        );
    }
}

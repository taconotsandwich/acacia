use super::*;

fn region(start: f32, end: f32) -> Region {
    Region {
        name: "Body".to_string(),
        start,
        end,
    }
}

fn invalid_event_text(error: AudioError) -> String {
    assert!(matches!(error, AudioError::InvalidEvent(_)), "{error:?}");
    error.to_string()
}

#[test]
fn empty_timeline_is_valid() {
    Timeline::default().validate().expect("nothing to reject");
}

#[test]
fn region_ending_before_it_starts_names_the_field() {
    let timeline = Timeline {
        regions: vec![region(0.0, 1.0), region(2.0, 1.5)],
        ..Timeline::default()
    };
    let text = invalid_event_text(timeline.validate().unwrap_err());
    assert!(text.contains("regions[1].end"), "{text}");
}

#[test]
fn loop_region_is_validated_under_its_own_name() {
    let timeline = Timeline {
        loop_region: Some(region(1.0, 1.0)),
        ..Timeline::default()
    };
    let text = invalid_event_text(timeline.validate().unwrap_err());
    assert!(text.contains("loop_region.end"), "{text}");

    let timeline = Timeline {
        loop_region: Some(region(-0.5, 1.0)),
        ..Timeline::default()
    };
    let text = invalid_event_text(timeline.validate().unwrap_err());
    assert!(text.contains("loop_region.start"), "{text}");
}

#[test]
fn negative_marker_position_names_the_field() {
    let timeline = Timeline {
        markers: vec![Marker {
            name: "Hit".to_string(),
            position_seconds: -0.1,
        }],
        ..Timeline::default()
    };
    let text = invalid_event_text(timeline.validate().unwrap_err());
    assert!(text.contains("markers[0].position_seconds"), "{text}");
}

fn actions(positions: impl IntoIterator<Item = f32>) -> Vec<TimelineAction> {
    positions
        .into_iter()
        .map(|position_seconds| TimelineAction {
            position_seconds,
            command: crate::EventCommand::SetGlobalParameter {
                parameter: "gain".into(),
                value: 0.5,
            },
        })
        .collect()
}

#[test]
fn a_timeline_holds_at_most_256_actions() {
    let timeline = |count: usize| Timeline {
        actions: actions((0..count).map(|index| index as f32)),
        ..Timeline::default()
    };
    timeline(256).validate().expect("the most actions a timeline holds");
    let text = invalid_event_text(timeline(257).validate().unwrap_err());
    assert!(text.contains("at most 256 actions"), "{text}");
}

#[test]
fn actions_run_in_position_order() {
    let timeline = |positions: Vec<f32>| Timeline {
        actions: actions(positions),
        ..Timeline::default()
    };
    timeline(vec![0.0, 0.5, 0.5, 2.0])
        .validate()
        .expect("ordered, with a shared position");
    let text = invalid_event_text(timeline(vec![0.0, 2.0, 0.5]).validate().unwrap_err());
    assert!(text.contains("actions must be ordered by position"), "{text}");
}

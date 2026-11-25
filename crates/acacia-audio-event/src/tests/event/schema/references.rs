use super::*;
use acacia_audio_event_model::Marker;

fn walks_agree(mut definition: AudioEventDefinition, expected: &[&str]) {
    assert_eq!(
        definition.asset_references().collect::<Vec<_>>(),
        expected,
        "{:?}",
        definition.instrument
    );
    for reference in definition.asset_references_mut() {
        reference.push_str(".moved");
    }
    let moved: Vec<String> = expected
        .iter()
        .map(|reference| format!("{reference}.moved"))
        .collect();
    assert_eq!(definition.asset_references().collect::<Vec<_>>(), moved);
}

#[test]
fn containers_report_every_event_they_can_start() {
    walks_agree(
        event(Instrument::Switch(switch())),
        &["audio://wood", "audio://metal", "audio://default"],
    );
    walks_agree(
        event(Instrument::Playlist(playlist())),
        &["audio://intro", "audio://a", "audio://b", "audio://stinger"],
    );
    walks_agree(
        event(Instrument::MusicSwitch(music_switch())),
        &[
            "audio://wood",
            "audio://metal",
            "audio://default",
            "audio://bridge",
            "audio://stinger",
        ],
    );
    walks_agree(
        event(Instrument::Dialogue(dialogue())),
        &["audio://hero", "audio://villain", "audio://fallback"],
    );
}

#[test]
fn multi_reports_clips_then_events() {
    walks_agree(
        event(Instrument::Multi {
            clips: vec!["audio://clip".into()],
            selection: SelectionMode::Random,
            events: vec!["audio://event".into()],
            sequence: None,
        }),
        &["audio://clip", "audio://event"],
    );
}

#[test]
fn event_layers_report_the_event_and_no_empty_clip() {
    walks_agree(
        event(Instrument::Layered {
            layers: vec![
                layer("audio://clip"),
                EventLayer {
                    event: Some("audio://event".into()),
                    ..Default::default()
                },
            ],
        }),
        &["audio://clip", "audio://event"],
    );
}

#[test]
fn timeline_stingers_and_event_destinations_are_reported() {
    let mut definition = single();
    definition.timeline.stingers = stingers();
    let mut jump = transition(event_destination());
    jump.instrument = Some(layer("audio://bridge"));
    definition.timeline.transitions = vec![jump];
    walks_agree(
        definition,
        &[
            "audio://clip",
            "audio://stinger",
            "audio://bridge",
            "audio://next",
        ],
    );
}

#[test]
fn marker_destinations_stay_out_of_the_walk() {
    let mut definition = single();
    definition.timeline.markers = vec![Marker {
        name: "next".into(),
        position_seconds: 1.0,
    }];
    definition.timeline.transitions = vec![transition(TransitionDestination::Marker {
        name: "next".into(),
        offset_seconds: 0.0,
    })];
    walks_agree(definition, &["audio://clip"]);
}

use super::*;
use acacia_audio_device::{schema::SequenceMode, schema::SequenceSettings};
use acacia_audio_mixer::event::parameter::ParameterFlags;
use acacia_audio_mixer::voice::fade::Fade;

#[test]
fn container_types_round_trip() {
    round_trip(&child_options());
    round_trip(&ChildOptions::default());
    round_trip(&switch_cases()[0]);
    round_trip(&switch());
    round_trip(&playlist());
    round_trip(&playlist().root);
    round_trip(&segment("audio://a", 3, 0.5));
    round_trip(&music_switch());
    round_trip(&music_rule());
    round_trip(&MusicRuleMatch::Any);
    round_trip(&dialogue());
    round_trip(&dialogue().entries[0]);
    round_trip(&SequenceMode::Continuous);
    round_trip(&SequenceSettings {
        mode: SequenceMode::Continuous,
        loop_count: 0,
        item_crossfade: Fade::linear(0.5),
    });
    round_trip(&crossfade("speed"));
    round_trip(&EventLayer {
        event: Some("audio://event".into()),
        crossfade: Some(crossfade("speed")),
        volume: 0.5,
        ..Default::default()
    });
    for sync in [
        MusicSync::Immediate,
        MusicSync::NextBeat,
        MusicSync::NextBar,
        MusicSync::NextCue {
            name: "drop".into(),
        },
        MusicSync::ExitCue,
    ] {
        round_trip(&sync);
    }
}

#[test]
fn new_instrument_variants_round_trip_in_a_definition() {
    for instrument in [
        Instrument::Switch(switch()),
        Instrument::Playlist(playlist()),
        Instrument::MusicSwitch(music_switch()),
        Instrument::Dialogue(dialogue()),
        Instrument::Multi {
            clips: vec!["audio://clip".into()],
            selection: SelectionMode::Sequential,
            events: vec!["audio://event".into()],
            sequence: Some(SequenceSettings::default()),
        },
        Instrument::Layered {
            layers: vec![EventLayer {
                event: Some("audio://event".into()),
                crossfade: Some(crossfade("speed")),
                ..Default::default()
            }],
        },
    ] {
        round_trip(&instrument);
        round_trip(&event(instrument));
    }
}

#[test]
fn instrument_tags_name_each_container() {
    for (instrument, tag) in [
        (Instrument::Switch(switch()), "switch"),
        (Instrument::Playlist(playlist()), "playlist"),
        (Instrument::MusicSwitch(music_switch()), "music_switch"),
        (Instrument::Dialogue(dialogue()), "dialogue"),
    ] {
        let json = serde_json::to_value(&instrument).unwrap();
        assert_eq!(json["type"], tag);
    }
}

#[test]
fn validate_accepts_each_container() {
    surface_event(Instrument::Switch(switch()))
        .validate()
        .unwrap();
    surface_event(Instrument::MusicSwitch(music_switch()))
        .validate()
        .unwrap();
    single_validates(Instrument::Playlist(playlist()));
    dialogue_event(Instrument::Dialogue(dialogue()))
        .validate()
        .unwrap();
}

fn single_validates(instrument: Instrument) {
    event(instrument).validate().unwrap();
}

#[test]
fn switch_rejects_invalid_data() {
    let cases: Edits<SwitchContainer, 7> = [
        (|switch| switch.parameter.clear(), "instrument.parameter"),
        (|switch| switch.cases.clear(), "instrument.cases"),
        (
            |switch| switch.cases[0].label.clear(),
            "instrument.cases[0].label",
        ),
        (
            |switch| switch.cases[1].label = "wood".into(),
            "instrument.cases[1].label",
        ),
        (
            |switch| switch.cases[0].event.clear(),
            "instrument.cases[0].event",
        ),
        (
            |switch| switch.default_event = Some(String::new()),
            "instrument.default_event",
        ),
        (
            |switch| switch.crossfade.seconds = -1.0,
            "instrument.crossfade",
        ),
    ];
    for (edit, expected) in cases {
        let mut invalid = switch();
        edit(&mut invalid);
        assert_invalid(
            surface_event(Instrument::Switch(invalid)).validate(),
            expected,
        );
    }
    let mut invalid = switch();
    invalid.child.parameters.insert("speed".into(), f32::NAN);
    assert_invalid(
        surface_event(Instrument::Switch(invalid)).validate(),
        "instrument.child",
    );
}

#[test]
fn switch_labels_must_match_the_declared_parameter() {
    let mut definition = event(Instrument::Switch(switch()));
    assert_invalid(definition.validate(), "unknown parameter 'surface'");
    definition.parameters = vec![continuous("surface", ParameterFlags::empty())];
    assert_invalid(definition.validate(), "must be a labeled parameter");
    definition.parameters = vec![labeled("surface", &["wood"])];
    assert_invalid(definition.validate(), "'metal' is not a label of 'surface'");
}

#[test]
fn playlist_rejects_invalid_data() {
    let invalid = |root| MusicPlaylist {
        root,
        stingers: StingerTable::default(),
        child: ChildOptions::default(),
    };
    let group = |children| PlaylistItem::Group {
        selection: SelectionMode::Random,
        children,
        loop_count: 1,
        weight: 1.0,
    };
    for (root, expected) in [
        (segment("", 1, 1.0), "segment event"),
        (segment("audio://a", 1, 0.0), "weight"),
        (segment("audio://a", 1, f32::NAN), "weight"),
        (group(Vec::new()), "at least one child"),
    ] {
        assert_invalid(
            event(Instrument::Playlist(invalid(root))).validate(),
            expected,
        );
    }

    let mut deep = segment("audio://a", 1, 1.0);
    for _ in 0..16 {
        deep = group(vec![deep]);
    }
    assert_invalid(
        event(Instrument::Playlist(invalid(deep))).validate(),
        "levels deep",
    );
    let wide = group(vec![segment("audio://a", 1, 1.0); 4096]);
    assert_invalid(
        event(Instrument::Playlist(invalid(wide))).validate(),
        "at most 4096 items",
    );

    let mut stinger_error = playlist();
    stinger_error.stingers.entries[0].event.clear();
    assert_invalid(
        event(Instrument::Playlist(stinger_error)).validate(),
        "instrument.stingers.entries[0].event",
    );
}

#[test]
fn music_switch_rejects_invalid_data() {
    let cases: Edits<MusicSwitchContainer, 9> = [
        (|music| music.cases.clear(), "instrument.cases"),
        (
            |music| {
                music.rules[0].from = MusicRuleMatch::Case {
                    label: "unknown".into(),
                }
            },
            "rules[0].from",
        ),
        (
            |music| {
                music.rules[0].to = MusicRuleMatch::Case {
                    label: "unknown".into(),
                }
            },
            "rules[0].to",
        ),
        (
            |music| {
                music.rules[0].sync = MusicSync::NextCue {
                    name: String::new(),
                }
            },
            "rules[0].sync",
        ),
        (|music| music.rules[0].fade_out.seconds = -1.0, "fade_out"),
        (|music| music.rules[0].fade_in.seconds = -1.0, "fade_in"),
        (
            |music| music.rules[0].bridge = Some(String::new()),
            "rules[0].bridge",
        ),
        (
            |music| music.rules[0].destination_marker = Some(String::new()),
            "rules[0].destination_marker",
        ),
        (
            |music| {
                let rule = music.rules[0].clone();
                music.rules.push(rule);
            },
            "already covers",
        ),
    ];
    for (edit, expected) in cases {
        let mut invalid = music_switch();
        edit(&mut invalid);
        assert_invalid(
            surface_event(Instrument::MusicSwitch(invalid)).validate(),
            expected,
        );
    }
    assert_invalid(
        event(Instrument::MusicSwitch(music_switch())).validate(),
        "unknown parameter 'surface'",
    );
}

#[test]
fn dialogue_rejects_invalid_data() {
    let cases: Edits<DialogueEvent, 7> = [
        (|dialogue| dialogue.arguments.clear(), "arguments"),
        (
            |dialogue| dialogue.arguments[1] = "speaker".into(),
            "arguments[1]",
        ),
        (
            |dialogue| {
                dialogue.entries.clear();
                dialogue.fallback = None;
            },
            "entries",
        ),
        (|dialogue| dialogue.entries[0].path.clear(), "path"),
        (
            |dialogue| dialogue.entries[0].event.clear(),
            "entries[0].event",
        ),
        (
            |dialogue| dialogue.entries[0].weight = 0.0,
            "entries[0].weight",
        ),
        (
            |dialogue| dialogue.fallback = Some(String::new()),
            "fallback",
        ),
    ];
    for (edit, expected) in cases {
        let mut invalid = dialogue();
        edit(&mut invalid);
        assert_invalid(
            dialogue_event(Instrument::Dialogue(invalid)).validate(),
            expected,
        );
    }
    assert_invalid(
        event(Instrument::Dialogue(dialogue())).validate(),
        "unknown parameter 'speaker'",
    );
    let mut unknown_label = dialogue();
    unknown_label.entries[0].path[0] = "narrator".into();
    assert_invalid(
        dialogue_event(Instrument::Dialogue(unknown_label)).validate(),
        "'narrator' is not a label of 'speaker'",
    );
    let mut fallback_only = dialogue();
    fallback_only.entries.clear();
    dialogue_event(Instrument::Dialogue(fallback_only))
        .validate()
        .unwrap();
}

#[test]
fn multi_accepts_events_and_sequence_settings() {
    let multi = |clips: Vec<String>, selection, events: Vec<String>, sequence| Instrument::Multi {
        clips,
        selection,
        events,
        sequence,
    };
    multi(
        Vec::new(),
        SelectionMode::Random,
        vec!["audio://event".into()],
        None,
    )
    .validate()
    .unwrap();
    multi(
        vec!["audio://clip".into()],
        SelectionMode::Sequential,
        vec!["audio://event".into()],
        Some(SequenceSettings::default()),
    )
    .validate()
    .unwrap();
    assert_invalid(
        multi(Vec::new(), SelectionMode::Random, Vec::new(), None).validate(),
        "clips",
    );
    assert_invalid(
        multi(
            vec![String::new()],
            SelectionMode::Random,
            vec!["audio://event".into()],
            None,
        )
        .validate(),
        "clips[0]",
    );
    assert_invalid(
        multi(Vec::new(), SelectionMode::Random, vec![String::new()], None).validate(),
        "events[0]",
    );
    assert_invalid(
        multi(
            vec!["audio://clip".into()],
            SelectionMode::Shuffle,
            Vec::new(),
            Some(SequenceSettings::default()),
        )
        .validate(),
        "sequential selection",
    );
    assert_invalid(
        multi(
            vec!["audio://clip".into()],
            SelectionMode::Sequential,
            Vec::new(),
            Some(SequenceSettings {
                item_crossfade: Fade {
                    seconds: -1.0,
                    ..Fade::NONE
                },
                ..Default::default()
            }),
        )
        .validate(),
        "sequence.item_crossfade",
    );
}

#[test]
fn layers_play_exactly_one_clip_or_event() {
    let layered = |layer: EventLayer| Instrument::Layered {
        layers: vec![layer],
    };
    layered(EventLayer {
        event: Some("audio://event".into()),
        ..Default::default()
    })
    .validate()
    .unwrap();
    assert_invalid(layered(EventLayer::default()).validate(), "layers[0].clip");
    assert_invalid(
        layered(EventLayer {
            event: Some(String::new()),
            ..Default::default()
        })
        .validate(),
        "layers[0].event",
    );
    assert_invalid(
        layered(EventLayer {
            clip: "audio://clip".into(),
            event: Some("audio://event".into()),
            ..Default::default()
        })
        .validate(),
        "either a clip or an event",
    );
}

#[test]
fn layer_crossfades_need_ordered_ranges_and_known_parameters() {
    let cases: Edits<LayerCrossfade, 5> = [
        (|fade| fade.parameter.clear(), "parameter"),
        (|fade| fade.end = fade.start, "below end"),
        (|fade| fade.start = f32::NAN, "below end"),
        (|fade| fade.fade_in = -1.0, "non-negative"),
        (|fade| fade.fade_out = 1.0, "fit inside the range"),
    ];
    for (edit, expected) in cases {
        let mut invalid = crossfade("speed");
        edit(&mut invalid);
        let instrument = Instrument::Layered {
            layers: vec![EventLayer {
                crossfade: Some(invalid),
                ..layer("audio://clip")
            }],
        };
        assert_invalid(instrument.validate(), expected);
    }

    let mut definition = event(Instrument::Layered {
        layers: vec![EventLayer {
            crossfade: Some(crossfade("speed")),
            ..layer("audio://clip")
        }],
    });
    assert_invalid(definition.validate(), "unknown parameter 'speed'");
    definition.parameters = vec![continuous("speed", ParameterFlags::empty())];
    definition.validate().unwrap();

    let builtin = event(Instrument::Layered {
        layers: vec![EventLayer {
            crossfade: Some(crossfade("Distance")),
            ..layer("audio://clip")
        }],
    });
    builtin.validate().unwrap();
}

#[test]
fn containers_keep_nested_rules_on_presets_and_quality() {
    let mut definition = surface_event(Instrument::Switch(switch()));
    definition.timeline.stingers = stingers();
    assert_invalid(definition.validate(), "cannot hold voice presets");

    let mut definition = surface_event(Instrument::Switch(switch()));
    definition.time_stretch.quality =
        acacia_audio_mixer::voice::time_stretch::TimeStretchQuality::HighQuality;
    assert_invalid(definition.validate(), "leaf events");
}

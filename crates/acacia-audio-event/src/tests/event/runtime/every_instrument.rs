//! One event of every instrument, created and played through the engine.

use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_device::notices::PendingNotice;
use acacia_audio_event_model::EventCommand;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::SelectionMode;
use acacia_audio_event_model::schema::SwitchCase;
use acacia_audio_event_model::schema::SwitchContainer;
use acacia_audio_event_model::{
    dialogue::DialogueEntry, dialogue::DialogueEvent, music_switch::MusicSwitchContainer, playlist::MusicPlaylist,
    playlist::PlaylistItem,
};
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;
use acacia_audio_mixer::event::snapshot::AudioSnapshot;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use std::collections::BTreeSet;

const TONE: &str = "tone";
const SOUND: &str = "sound";
const SNAPSHOT: &str = "duck";
const SNAPSHOT_DB: f32 = -12.0;
const LABEL: &str = "only";

/// What an event of a variant does to the mix once it starts.
enum Proof {
    /// Its own audio comes out at this gain.
    Sounds(f32),
    /// As `Sounds`, but only after the game answers its request for a clip.
    SoundsOnceSupplied(f32),
    /// A voice already playing drops to this gain.
    Ducks(f32),
}

/// What each variant must do. No wildcard arm: a new variant does not compile
/// until it has a row here, and `covers_every_variant` fails until `instruments`
/// builds one.
fn proof(instrument: &Instrument) -> Proof {
    match instrument {
        Instrument::Command { .. } => Proof::Sounds(1.0),
        Instrument::Snapshot { .. } => Proof::Ducks(10.0_f32.powf(SNAPSHOT_DB / 20.0)),
        Instrument::Nested { .. } => Proof::Sounds(1.0),
        Instrument::Layered { layers } => Proof::Sounds(layers.iter().map(|l| l.volume).sum()),
        Instrument::Single { .. } => Proof::Sounds(1.0),
        Instrument::Multi { .. } => Proof::Sounds(1.0),
        Instrument::Scatterer { .. } => Proof::Sounds(1.0),
        Instrument::Programmer { .. } => Proof::SoundsOnceSupplied(1.0),
        Instrument::Switch(_) => Proof::Sounds(1.0),
        Instrument::Playlist(_) => Proof::Sounds(1.0),
        Instrument::MusicSwitch(_) => Proof::Sounds(1.0),
        Instrument::Dialogue(_) => Proof::Sounds(1.0),
    }
}

fn instruments() -> Vec<Instrument> {
    let layer = |volume| EventLayer {
        clip: TONE.into(),
        volume,
        playback_rate: 1.0,
        ..Default::default()
    };
    let case = || SwitchCase {
        label: LABEL.into(),
        event: SOUND.into(),
    };
    vec![
        Instrument::Command {
            command: EventCommand::StartEvent {
                event: SOUND.into(),
                parameters: Default::default(),
            },
        },
        Instrument::Snapshot {
            snapshot: SNAPSHOT.into(),
            duration_seconds: None,
        },
        Instrument::Nested {
            event: SOUND.into(),
            parameters: Default::default(),
            inherit_parameters: false,
            inherit_bus: false,
        },
        Instrument::Layered {
            layers: vec![layer(0.25), layer(0.5)],
        },
        Instrument::Single { clip: TONE.into() },
        Instrument::Multi {
            clips: vec![TONE.into()],
            selection: SelectionMode::Sequential,
            events: Vec::new(),
            sequence: None,
        },
        Instrument::Scatterer {
            clips: vec![TONE.into()],
            interval_seconds: (0.01, 0.01),
            spread: 0.0,
            count: 1,
        },
        Instrument::Programmer { name: "line".into() },
        Instrument::Switch(SwitchContainer {
            parameter: "case".into(),
            cases: vec![case()],
            default_event: None,
            crossfade: AudioFade::IMMEDIATE,
            child: Default::default(),
        }),
        Instrument::Playlist(MusicPlaylist {
            root: PlaylistItem::Segment {
                event: SOUND.into(),
                loop_count: 1,
                weight: 1.0,
            },
            stingers: Default::default(),
            child: Default::default(),
        }),
        Instrument::MusicSwitch(MusicSwitchContainer {
            parameter: "case".into(),
            cases: vec![case()],
            default_event: None,
            rules: Vec::new(),
            stingers: Default::default(),
            child: Default::default(),
        }),
        Instrument::Dialogue(DialogueEvent {
            arguments: vec!["case".into()],
            entries: vec![DialogueEntry {
                path: vec![LABEL.into()],
                event: SOUND.into(),
                weight: 1.0,
            }],
            fallback: None,
            child: Default::default(),
        }),
    ]
}

fn tag(instrument: &Instrument) -> String {
    serde_json::to_value(instrument).unwrap()["type"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// Every variant's tag, which serde lists when it refuses an unknown one.
fn every_tag() -> BTreeSet<String> {
    serde_json::from_str::<Instrument>(r#"{"type":"?"}"#)
        .unwrap_err()
        .to_string()
        .split('`')
        .skip(3)
        .step_by(2)
        .map(str::to_owned)
        .collect()
}

fn harness() -> Harness {
    let mut h = Harness::new(256);
    h.clip(TONE, 48_000);
    let sound = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&sound);
    acacia_loader::engine::handle_set_loaded(
        &sound,
        acacia_audio_event_model::AudioEvent::from(definition(Instrument::Single { clip: TONE.into() })),
    );
    h.definitions.insert(SOUND.into(), sound);
    let snapshot = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&snapshot);
    acacia_loader::engine::handle_set_loaded(
        &snapshot,
        AudioSnapshot {
            name: SNAPSHOT.into(),
            priority: 1,
            bus_volumes: vec![("Master".into(), SNAPSHOT_DB)],
            effect_params: vec![],
            fade_in_seconds: 0.0,
            fade_out_seconds: 0.0,
        },
    );
    h.snapshots.insert(SNAPSHOT.into(), snapshot);
    h
}

/// A block of output once anything starting has had time to reach the mix.
fn settled(h: &mut Harness) -> Vec<f32> {
    for _ in 0..4 {
        h.render(480);
        h.tick();
    }
    h.render(480)
}

/// The output is `Harness::clip`'s centred tone at `gain`.
#[track_caller]
fn level(output: &[f32], gain: f32, tag: &str) {
    let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * gain;
    assert!(
        output.iter().all(|value| (value - expected).abs() < 1e-5),
        "{tag}: {:?} != {expected}",
        &output[..8],
    );
}

#[test]
fn covers_every_variant() {
    let built: BTreeSet<_> = instruments().iter().map(tag).collect();
    assert_eq!(built, every_tag());
    assert_eq!(built.len(), instruments().len());
}

#[test]
fn every_instrument_creates_and_plays() {
    for instrument in instruments() {
        let tag = tag(&instrument);
        let proof = proof(&instrument);
        let mut h = harness();
        let mut event = definition(instrument);
        event.parameters = vec![AudioEventParameterInfo {
            name: "case".into(),
            kind: ParameterKind::Labeled {
                labels: vec![LABEL.into()],
                default: 0,
            },
            flags: AudioEventParameterFlags::empty(),
        }];
        let before = match proof {
            Proof::Ducks(_) => {
                let tone = h.clips[TONE].get().unwrap();
                h.audio.play(&tone, &AudioPlayOptions::default()).unwrap();
                1.0
            }
            Proof::Sounds(_) | Proof::SoundsOnceSupplied(_) => 0.0,
        };
        let id = h.events.create(Arc::new(event)).unwrap();
        level(&settled(&mut h), before, &tag);

        h.events.start(id, Quantization::Immediate).unwrap();
        h.tick();
        let after = match proof {
            Proof::Sounds(gain) | Proof::Ducks(gain) => gain,
            Proof::SoundsOnceSupplied(gain) => {
                level(&settled(&mut h), 0.0, &tag);
                assert!(
                    h.events
                        .drain_notices()
                        .any(|notice| matches!(notice, PendingNotice::ProgrammerRequest(_))),
                    "{tag}: asked for no clip",
                );
                let clip = h.clips[TONE].get().unwrap();
                h.events.set_programmer_clip(id, &clip).unwrap();
                h.tick();
                gain
            }
        };
        level(&settled(&mut h), after, &tag);
    }
}

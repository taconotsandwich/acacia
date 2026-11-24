use acacia_audio_mixer::voice::fade::Fade;
use acacia_core::Asset;

use super::*;
use acacia_audio_core::AudioCodec;
use acacia_audio_device::{
    schema::AudioConversionProfile, schema::AudioConversionSettings, schema::AudioConversionTarget,
    schema::AudioStateEntry, schema::AudioStateGroup, schema::AudioStateTransition,
    schema::CONVERSION_TARGETS,
};
use acacia_audio_spatial::{schema::AudioSurfaceMaterial, spatial::occlusion::OcclusionParams};

/// Documents also travel as postcard payloads, which are positional.
fn document_round_trip<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: &T) {
    round_trip(value);
    let bytes = postcard::to_allocvec(value).unwrap();
    let decoded: T = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(&decoded, value);
}

fn state_group() -> AudioStateGroup {
    AudioStateGroup {
        name: "combat".into(),
        states: vec![
            AudioStateEntry {
                name: "calm".into(),
                snapshot: None,
            },
            AudioStateEntry {
                name: "fight".into(),
                snapshot: Some("audio://fight".into()),
            },
        ],
        default_state: "calm".into(),
        default_transition: Fade::linear(0.5),
        transitions: vec![AudioStateTransition {
            from: "calm".into(),
            to: "fight".into(),
            fade: Fade::linear(0.1),
        }],
    }
}

fn material() -> AudioSurfaceMaterial {
    AudioSurfaceMaterial {
        name: "concrete".into(),
        transmission: OcclusionParams {
            occlusion: 0.8,
            obstruction: 0.4,
        },
        absorption: [0.1, 0.2, 0.3],
    }
}

fn profile() -> AudioConversionProfile {
    AudioConversionProfile {
        name: "music".into(),
        settings: AudioConversionSettings {
            codec: AudioCodec::Flac,
            channels: Some(2),
            sample_rate: Some(44_100),
            quality: 0.75,
        },
        targets: vec![AudioConversionTarget {
            target: "android".into(),
            settings: AudioConversionSettings {
                codec: AudioCodec::Opus,
                channels: Some(1),
                sample_rate: Some(24_000),
                quality: 0.25,
            },
        }],
    }
}

#[test]
fn documents_round_trip_in_both_encodings() {
    document_round_trip(&state_group());
    document_round_trip(&state_group().states[1]);
    document_round_trip(&state_group().transitions[0]);
    document_round_trip(&material());
    document_round_trip(&profile());
    document_round_trip(&profile().settings);
    document_round_trip(&profile().targets[0]);
    document_round_trip(&AudioConversionSettings::default());
}

#[test]
fn documents_name_their_asset_types() {
    assert_eq!(AudioStateGroup::TYPE_NAME, "acacia.audio.audiostategroup");
    assert_eq!(
        AudioSurfaceMaterial::TYPE_NAME,
        "acacia.audio.audiosurfacematerial"
    );
    assert_eq!(
        AudioConversionProfile::TYPE_NAME,
        "acacia.audio.audioconversionprofile"
    );
}

#[test]
fn from_value_validates_documents() {
    let group = state_group();
    assert_eq!(
        AudioStateGroup::from_value(to_value(&group).unwrap()).unwrap(),
        group
    );
    let mut invalid = group;
    invalid.default_state = "unknown".into();
    assert_invalid(
        AudioStateGroup::from_value(to_value(&invalid).unwrap()).map(|_| ()),
        "default_state",
    );

    let surface = material();
    assert_eq!(
        AudioSurfaceMaterial::from_value(to_value(&surface).unwrap()).unwrap(),
        surface
    );
    let mut invalid = surface;
    invalid.name.clear();
    assert_invalid(
        AudioSurfaceMaterial::from_value(to_value(&invalid).unwrap()).map(|_| ()),
        "name",
    );

    let conversion = profile();
    assert_eq!(
        AudioConversionProfile::from_value(to_value(&conversion).unwrap()).unwrap(),
        conversion
    );
    let mut invalid = conversion;
    invalid.settings.quality = 2.0;
    assert_invalid(
        AudioConversionProfile::from_value(to_value(&invalid).unwrap()).map(|_| ()),
        "settings.quality",
    );
}

#[test]
fn state_groups_reject_invalid_data() {
    state_group().validate().unwrap();
    let cases: Edits<AudioStateGroup, 10> = [
        (|group| group.name.clear(), "name"),
        (|group| group.states.clear(), "states"),
        (|group| group.states[0].name.clear(), "states[0].name"),
        (
            |group| group.states[1].name = "calm".into(),
            "states[1].name",
        ),
        (
            |group| group.states[1].snapshot = Some(String::new()),
            "states[1].snapshot",
        ),
        (
            |group| group.default_state = "unknown".into(),
            "default_state",
        ),
        (
            |group| group.default_transition.seconds = -1.0,
            "default_transition",
        ),
        (
            |group| group.transitions[0].to = "calm".into(),
            "transitions[0].to",
        ),
        (
            |group| group.transitions[0].from = "unknown".into(),
            "transitions[0].from",
        ),
        (
            |group| {
                let transition = group.transitions[0].clone();
                group.transitions.push(transition);
            },
            "transitions[1]",
        ),
    ];
    for (edit, expected) in cases {
        let mut group = state_group();
        edit(&mut group);
        assert_invalid(group.validate(), expected);
    }
}

#[test]
fn state_groups_report_their_snapshots() {
    let mut group = state_group();
    assert_eq!(
        group.asset_references().collect::<Vec<_>>(),
        ["audio://fight"]
    );
    for reference in group.asset_references_mut() {
        *reference = "audio://moved".into();
    }
    assert_eq!(group.states[1].snapshot.as_deref(), Some("audio://moved"));
}

#[test]
fn materials_reject_invalid_data() {
    material().validate().unwrap();
    let cases: Edits<AudioSurfaceMaterial, 4> = [
        (|surface| surface.name.clear(), "name"),
        (|surface| surface.absorption[0] = -0.1, "absorption[0]"),
        (|surface| surface.absorption[2] = f32::NAN, "absorption[2]"),
        (
            |surface| surface.transmission.occlusion = 2.0,
            "transmission",
        ),
    ];
    for (edit, expected) in cases {
        let mut surface = material();
        edit(&mut surface);
        assert_invalid(surface.validate(), expected);
    }
}

#[test]
fn conversion_profiles_reject_invalid_data() {
    profile().validate().unwrap();
    let cases: Edits<AudioConversionProfile, 10> = [
        (|profile| profile.name.clear(), "name"),
        (
            |profile| profile.settings.quality = -0.5,
            "settings.quality",
        ),
        (
            |profile| profile.settings.channels = Some(0),
            "settings.channels",
        ),
        (
            |profile| profile.settings.channels = Some(u16::MAX),
            "settings.channels",
        ),
        (
            |profile| profile.settings.sample_rate = Some(0),
            "settings.sample_rate",
        ),
        (
            |profile| profile.settings.codec = AudioCodec::Mp3,
            "settings.codec: mp3 has no reproducible encoder",
        ),
        (
            |profile| profile.targets[0].settings.sample_rate = Some(44_100),
            "targets[0].settings.sample_rate",
        ),
        (
            |profile| profile.targets[0].target.clear(),
            "targets[0].target",
        ),
        (
            |profile| profile.targets[0].target = "playstation".into(),
            "targets[0].target",
        ),
        (
            |profile| {
                let target = profile.targets[0].clone();
                profile.targets.push(target);
            },
            "targets[1].target",
        ),
    ];
    for (edit, expected) in cases {
        let mut invalid = profile();
        edit(&mut invalid);
        assert_invalid(invalid.validate(), expected);
    }
}

/// A profile may override exactly the platforms the importer encodes for.
#[test]
fn conversion_targets_are_the_import_platforms() {
    for target in CONVERSION_TARGETS {
        acacia_asset::ImportTarget::standard(target, acacia_asset::ImportRole::Client)
            .unwrap_or_else(|error| panic!("{target} is no import platform: {error}"));
    }
    assert!(
        acacia_asset::ImportTarget::standard("playstation", acacia_asset::ImportRole::Client)
            .is_err()
    );
}

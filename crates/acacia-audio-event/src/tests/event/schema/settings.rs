use acacia_audio_core::engine::AssetReferences;
use acacia_audio_core::engine::Validate;
use glam::Vec3;

use super::*;
use acacia_audio_event_model::{schema::AudioLanguageVariant, schema::AudioLanguageVariantsDefinition};
use acacia_audio_mixer::{
    backend::AudioBackend, schema::hdr::AudioHdrConfig, schema::hdr::AudioHdrReleaseMode,
    schema::output::AmbisonicOrder, schema::output::AudioObjectConfig, schema::output::SecondaryOutputConfig,
};
use acacia_audio_spatial::{
    schema::AudioDiffractionSettings, schema::AudioPortal, schema::AudioReflectSettings, schema::AudioRoom,
    schema::MultiPositionEmitter, schema::MultiPositionMode, spatial::spatializer::AudioSpatializer,
};

fn room() -> AudioRoom {
    AudioRoom::default()
        .with_name("hall")
        .unwrap()
        .with_room_tone(Some("audio://tone".into()))
        .unwrap()
        .with_room_tone_volume(0.25)
        .unwrap()
        .with_wall_material(Some("audio://concrete".into()))
        .unwrap()
}

fn portal() -> AudioPortal {
    AudioPortal::default()
        .with_name("door")
        .unwrap()
        .with_front_room(Some("hall".into()))
        .unwrap()
        .with_back_room(None)
        .unwrap()
        .with_openness(0.5)
        .unwrap()
}

fn secondary_output() -> SecondaryOutputConfig {
    SecondaryOutputConfig {
        name: "controller".into(),
        bus: "pad".into(),
        device: Some("Pad Speaker".into()),
        backend: Some(AudioBackend::CoreAudio),
        volume_db: -3.0,
    }
}

fn language_variants() -> AudioLanguageVariantsDefinition {
    AudioLanguageVariantsDefinition {
        reference: "audio://line".into(),
        variants: vec![AudioLanguageVariant {
            language: "fr".into(),
            reference: "audio://line_fr".into(),
        }],
    }
}

fn assert_refused(result: Result<(), AudioError>, expected: &str) {
    match result {
        Err(AudioError::InvalidParameter { name, reason }) => {
            let text = format!("{name}: {reason}");
            assert!(text.contains(expected), "'{expected}' not in: {text}");
        }
        other => panic!("expected a refused parameter naming '{expected}', got {other:?}"),
    }
}

#[test]
fn settings_round_trip() {
    round_trip(&AudioHdrConfig::default());
    round_trip(
        &AudioHdrConfig::default()
            .with_threshold_db(-6.0)
            .with_ratio(2.0)
            .with_attack_seconds(0.01)
            .with_release_seconds(0.5)
            .with_release_mode(AudioHdrReleaseMode::Linear),
    );
    round_trip(&room());
    round_trip(&portal());
    round_trip(&AudioDiffractionSettings::default());
    round_trip(
        &AudioReflectSettings::default()
            .with_enabled(true)
            .with_max_order(3)
            .with_max_reflections(8)
            .with_max_distance(40.0)
            .with_level_db(-6.0),
    );
    round_trip(&MultiPositionEmitter::new(vec![Vec3::ZERO, Vec3::X], MultiPositionMode::MultiSource).unwrap());
    round_trip(&secondary_output());
    round_trip(&AmbisonicOrder::new(5).unwrap());
    round_trip(&AudioObjectConfig {
        bus: "objects".into(),
        max_objects: 16,
        fallback: AudioSpatializer::HRTF,
    });
    round_trip(&language_variants());
    round_trip(&language_variants().variants[0]);
}

#[test]
fn hdr_rejects_invalid_data() {
    AudioHdrConfig::default().validate().unwrap();
    let cases: Edits<AudioHdrConfig, 4> = [
        (|hdr| hdr.threshold_db = f32::NAN, "threshold_db"),
        (|hdr| hdr.ratio = 0.5, "ratio"),
        (|hdr| hdr.attack_seconds = -1.0, "attack_seconds"),
        (|hdr| hdr.release_seconds = f32::INFINITY, "release_seconds"),
    ];
    for (edit, expected) in cases {
        let mut hdr = AudioHdrConfig::default();
        edit(&mut hdr);
        assert_refused(hdr.validate(), expected);
    }
}

#[test]
fn rooms_refuse_invalid_data_and_keep_what_they_had() {
    let cases: Refusals<AudioRoom, 4> = [
        (|room| room.set_name(""), "name"),
        (|room| room.set_room_tone(Some(String::new())), "room_tone"),
        (|room| room.set_room_tone_volume(f32::NAN), "room_tone_volume"),
        (|room| room.set_wall_material(Some(String::new())), "wall_material"),
    ];
    for (edit, expected) in cases {
        let mut kept = room();
        assert_refused(edit(&mut kept), expected);
        assert_eq!(kept, room());
    }
}

#[test]
fn rooms_report_their_assets() {
    let mut hall = room();
    assert_eq!(
        hall.asset_references().collect::<Vec<_>>(),
        ["audio://tone", "audio://concrete"]
    );
    for reference in hall.asset_references_mut() {
        reference.push_str(".moved");
    }
    assert_eq!(
        hall.asset_references().collect::<Vec<_>>(),
        ["audio://tone.moved", "audio://concrete.moved"]
    );
}

#[test]
fn portals_refuse_invalid_data_and_keep_what_they_had() {
    portal().validate().unwrap();
    let cases: Refusals<AudioPortal, 3> = [
        (|portal| portal.set_name(""), "name"),
        (|portal| portal.set_front_room(Some(String::new())), "front_room"),
        (|portal| portal.set_openness(1.5), "openness"),
    ];
    for (edit, expected) in cases {
        let mut kept = portal();
        assert_refused(edit(&mut kept), expected);
        assert_eq!(kept, portal());
    }
    let mut same = portal();
    same.set_back_room(same.front_room().map(str::to_owned)).unwrap();
    assert_refused(same.validate(), "must differ");
    let mut lone = portal();
    lone.set_front_room(None).unwrap();
    lone.set_back_room(None).unwrap();
    assert_refused(lone.validate(), "a room on one side");
}

#[test]
fn diffraction_rejects_invalid_data() {
    AudioDiffractionSettings::default().validate().unwrap();
    let cases: Edits<AudioDiffractionSettings, 5> = [
        (|settings| settings.points.clear(), "points"),
        (|settings| settings.points = vec![(0.0, 0.0); 65], "points"),
        (|settings| settings.points[0].0 = -1.0, "points: each angle"),
        (|settings| settings.points[1].1 = 1.5, "points: must be between 0 and 1"),
        (|settings| settings.points[1].0 = 0.0, "points:"),
    ];
    for (edit, expected) in cases {
        let mut settings = AudioDiffractionSettings::default();
        edit(&mut settings);
        assert_refused(settings.validate(), expected);
    }
}

#[test]
fn reflections_and_positions_reject_invalid_data() {
    AudioReflectSettings::default().validate().unwrap();
    let cases: Edits<AudioReflectSettings, 5> = [
        (|settings| settings.max_order = 0, "max_order"),
        (|settings| settings.max_order = 5, "max_order"),
        (|settings| settings.max_reflections = 0, "max_reflections"),
        (|settings| settings.max_distance = 0.0, "max_distance"),
        (|settings| settings.level_db = f32::NAN, "level_db"),
    ];
    for (edit, expected) in cases {
        let mut settings = AudioReflectSettings::default();
        edit(&mut settings);
        assert_refused(settings.validate(), expected);
    }

    let emitter = |positions| MultiPositionEmitter::new(positions, MultiPositionMode::default());
    emitter(vec![Vec3::ZERO]).unwrap().validate().unwrap();
    for refused in [Vec::new(), vec![Vec3::ZERO; 65], vec![Vec3::ZERO, Vec3::NAN]] {
        assert_refused(emitter(refused).map(drop), "positions");
    }
}

#[test]
fn outputs_reject_invalid_data() {
    secondary_output().validate().unwrap();
    let cases: Edits<SecondaryOutputConfig, 4> = [
        (|output| output.name.clear(), "name"),
        (|output| output.bus.clear(), "bus"),
        (|output| output.device = Some(String::new()), "device"),
        (|output| output.volume_db = f32::NAN, "volume_db"),
    ];
    for (edit, expected) in cases {
        let mut output = secondary_output();
        edit(&mut output);
        assert_refused(output.validate(), expected);
    }

    for order in 1..=5 {
        assert_eq!(AmbisonicOrder::new(order).unwrap().value(), order);
    }
    assert_eq!(AmbisonicOrder::default(), AmbisonicOrder::new(1).unwrap());
    assert_eq!(AmbisonicOrder::new(1).unwrap().channel_count(), 4);
    assert_eq!(AmbisonicOrder::new(5).unwrap().channel_count(), 36);
    assert_refused(AmbisonicOrder::new(0).map(drop), "order");
    assert_refused(AmbisonicOrder::new(6).map(drop), "order");

    let objects = |bus: &str, max_objects| AudioObjectConfig {
        bus: bus.into(),
        max_objects,
        fallback: AudioSpatializer::default(),
    };
    objects("objects", 1).validate().unwrap();
    assert_refused(objects("", 1).validate(), "bus");
    assert_refused(objects("objects", 0).validate(), "max_objects");
}

#[test]
fn language_variants_reject_invalid_data() {
    language_variants().validate().unwrap();
    let cases: Edits<AudioLanguageVariantsDefinition, 4> = [
        (|variants| variants.reference.clear(), "reference"),
        (|variants| variants.variants[0].language.clear(), "variants[0].language"),
        (
            |variants| variants.variants[0].reference.clear(),
            "variants[0].reference",
        ),
        (
            |variants| {
                let variant = variants.variants[0].clone();
                variants.variants.push(variant);
            },
            "variants[1].language",
        ),
    ];
    for (edit, expected) in cases {
        let mut invalid = language_variants();
        edit(&mut invalid);
        assert_invalid(invalid.validate(), expected);
    }

    let mut variants = language_variants();
    assert_eq!(
        variants.asset_references().collect::<Vec<_>>(),
        ["audio://line", "audio://line_fr"]
    );
    for reference in variants.asset_references_mut() {
        reference.push_str(".moved");
    }
    assert_eq!(variants.variants[0].reference, "audio://line_fr.moved");
}

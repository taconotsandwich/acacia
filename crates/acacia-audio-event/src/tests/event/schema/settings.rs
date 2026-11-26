use glam::{Quat, Vec3};

use super::*;
use acacia_audio_event_model::{schema::AudioLanguageVariant, schema::AudioLanguageVariants};
use acacia_audio_mixer::{
    backend::AudioBackend, schema::hdr::HdrConfig, schema::hdr::HdrReleaseMode,
    schema::output::AmbisonicOrder, schema::output::AudioObjectConfig,
    schema::output::SecondaryOutputConfig,
};
use acacia_audio_spatial::{
    reverb_zone::ReverbZoneBounds, schema::AudioDiffractionSettings, schema::AudioPortal,
    schema::AudioReflectSettings, schema::AudioRoom, schema::MultiPositionEmitter,
    schema::MultiPositionMode, spatial::hrtf::Spatializer,
};

fn box_bounds() -> ReverbZoneBounds {
    ReverbZoneBounds::Box {
        center: Vec3::new(1.0, 2.0, 3.0),
        half_extents: Vec3::splat(2.0),
        rotation: Quat::IDENTITY,
    }
}

fn invalid_bounds() -> ReverbZoneBounds {
    ReverbZoneBounds::Sphere {
        center: Vec3::ZERO,
        radius: -1.0,
    }
}

fn room() -> AudioRoom {
    AudioRoom {
        name: "hall".into(),
        bounds: box_bounds(),
        priority: 2,
        reverb_bus: Some("hall_reverb".into()),
        reverb_level: 0.5,
        room_tone: Some("audio://tone".into()),
        room_tone_volume: 0.25,
        wall_material: Some("audio://concrete".into()),
    }
}

fn portal() -> AudioPortal {
    AudioPortal {
        name: "door".into(),
        bounds: ReverbZoneBounds::default(),
        front_room: Some("hall".into()),
        back_room: None,
        openness: 0.5,
    }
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

fn language_variants() -> AudioLanguageVariants {
    AudioLanguageVariants {
        reference: "audio://line".into(),
        variants: vec![AudioLanguageVariant {
            language: "fr".into(),
            reference: "audio://line_fr".into(),
        }],
    }
}

#[test]
fn settings_round_trip() {
    round_trip(&HdrConfig::default());
    round_trip(&HdrConfig {
        threshold_db: -6.0,
        ratio: 2.0,
        attack_seconds: 0.01,
        release_seconds: 0.5,
        release_mode: HdrReleaseMode::Linear,
    });
    round_trip(&room());
    round_trip(&portal());
    round_trip(&AudioDiffractionSettings::default());
    round_trip(&AudioReflectSettings {
        enabled: true,
        max_order: 3,
        max_reflections: 8,
        max_distance: 40.0,
        level_db: -6.0,
    });
    round_trip(&MultiPositionEmitter {
        positions: vec![Vec3::ZERO, Vec3::X],
        mode: MultiPositionMode::MultiSource,
    });
    round_trip(&secondary_output());
    round_trip(&AmbisonicOrder(5));
    round_trip(&AudioObjectConfig {
        bus: "objects".into(),
        max_objects: 16,
        fallback: Spatializer::Hrtf,
    });
    round_trip(&language_variants());
    round_trip(&language_variants().variants[0]);
}

#[test]
fn hdr_rejects_invalid_data() {
    HdrConfig::default().validate().unwrap();
    let cases: Edits<HdrConfig, 4> = [
        (|hdr| hdr.threshold_db = f32::NAN, "threshold_db"),
        (|hdr| hdr.ratio = 0.5, "ratio"),
        (|hdr| hdr.attack_seconds = -1.0, "attack_seconds"),
        (|hdr| hdr.release_seconds = f32::INFINITY, "release_seconds"),
    ];
    for (edit, expected) in cases {
        let mut hdr = HdrConfig::default();
        edit(&mut hdr);
        assert_invalid(hdr.validate(), expected);
    }
}

#[test]
fn rooms_reject_invalid_data() {
    room().validate().unwrap();
    let cases: Edits<AudioRoom, 7> = [
        (|room| room.name.clear(), "name"),
        (|room| room.bounds = invalid_bounds(), "bounds"),
        (|room| room.reverb_bus = Some(String::new()), "reverb_bus"),
        (|room| room.reverb_level = -1.0, "reverb_level"),
        (|room| room.room_tone = Some(String::new()), "room_tone"),
        (|room| room.room_tone_volume = f32::NAN, "room_tone_volume"),
        (
            |room| room.wall_material = Some(String::new()),
            "wall_material",
        ),
    ];
    for (edit, expected) in cases {
        let mut invalid = room();
        edit(&mut invalid);
        assert_invalid(invalid.validate(), expected);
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
fn portals_reject_invalid_data() {
    portal().validate().unwrap();
    let cases: Edits<AudioPortal, 6> = [
        (|portal| portal.name.clear(), "name"),
        (|portal| portal.bounds = invalid_bounds(), "bounds"),
        (
            |portal| portal.front_room = Some(String::new()),
            "front_room",
        ),
        (|portal| portal.front_room = None, "a room on one side"),
        (
            |portal| portal.back_room = portal.front_room.clone(),
            "must differ",
        ),
        (|portal| portal.openness = 1.5, "openness"),
    ];
    for (edit, expected) in cases {
        let mut invalid = portal();
        edit(&mut invalid);
        assert_invalid(invalid.validate(), expected);
    }
}

#[test]
fn diffraction_rejects_invalid_data() {
    AudioDiffractionSettings::default().validate().unwrap();
    let cases: Edits<AudioDiffractionSettings, 5> = [
        (|settings| settings.points.clear(), "points"),
        (|settings| settings.points = vec![(0.0, 0.0); 65], "points"),
        (|settings| settings.points[0].0 = -1.0, "points[0].0"),
        (|settings| settings.points[1].1 = 1.5, "points[1].1"),
        (|settings| settings.points[1].0 = 0.0, "points[1].0"),
    ];
    for (edit, expected) in cases {
        let mut settings = AudioDiffractionSettings::default();
        edit(&mut settings);
        assert_invalid(settings.validate(), expected);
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
        assert_invalid(settings.validate(), expected);
    }

    let emitter = |positions| MultiPositionEmitter {
        positions,
        mode: MultiPositionMode::default(),
    };
    emitter(vec![Vec3::ZERO]).validate().unwrap();
    assert_invalid(emitter(Vec::new()).validate(), "positions");
    assert_invalid(emitter(vec![Vec3::ZERO; 65]).validate(), "positions");
    assert_invalid(
        emitter(vec![Vec3::ZERO, Vec3::NAN]).validate(),
        "positions[1]",
    );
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
        assert_invalid(output.validate(), expected);
    }

    for order in 1..=5 {
        AmbisonicOrder(order).validate().unwrap();
    }
    assert_eq!(AmbisonicOrder::default(), AmbisonicOrder(1));
    assert_eq!(AmbisonicOrder(1).channel_count(), 4);
    assert_eq!(AmbisonicOrder(5).channel_count(), 36);
    assert_invalid(AmbisonicOrder(0).validate(), "order");
    assert_invalid(AmbisonicOrder(6).validate(), "order");

    let objects = |bus: &str, max_objects| AudioObjectConfig {
        bus: bus.into(),
        max_objects,
        fallback: Spatializer::default(),
    };
    objects("objects", 1).validate().unwrap();
    assert_invalid(objects("", 1).validate(), "bus");
    assert_invalid(objects("objects", 0).validate(), "max_objects");
}

#[test]
fn language_variants_reject_invalid_data() {
    language_variants().validate().unwrap();
    let cases: Edits<AudioLanguageVariants, 4> = [
        (|variants| variants.reference.clear(), "reference"),
        (
            |variants| variants.variants[0].language.clear(),
            "variants[0].language",
        ),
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

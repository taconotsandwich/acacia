use acacia_audio_core::channels::SpeakerLayout;
use acacia_audio_device::AudioMixer;
use acacia_audio_device::AudioState;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_spatial::schema::AudioReflectSettings;
use acacia_audio_spatial::spatial::ListenerState;
use acacia_audio_spatial::spatial::listeners::AudioListener;
use acacia_audio_spatial::{
    spatial::hrtf::Spatializer, spatial::listeners::ListenerBlend,
    spatial::listeners::ListenerSelection,
};
use acacia_audio_voice::voice::source::VoiceState;

#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::state::options::Placement;
use acacia_audio_mixer::state::options::PlayOptions;

use super::*;
#[cfg(all(test, feature = "dimension-3d"))]
use acacia_audio_mixer::mixer::state::render::reflections::ReflectionLimits;

#[test]
fn a_tap_outlasts_the_source_and_then_the_voice_ends() {
    let mut scene = Scene::new(AudioReflectSettings::default(), 0.0);
    let voice = scene.play(&impulse(), SOURCE, false);
    prepare(&scene.run, storage(limits()));
    set_taps(&scene.run, voice, &[tap(1_000)]);
    scene.run.render(990);
    assert!(scene.run.audio.voice_state(voice) != VoiceState::Inactive);
    scene.run.render(200);
    assert!(magnitude(at(&scene.run.samples, 1_000)) > 0.0);
    scene.run.render(256);
    assert_eq!(scene.run.audio.voice_state(voice), VoiceState::Inactive);
}

#[test]
fn growing_storage_under_a_tap_changes_nothing_in_the_mix() {
    let render = |grow: bool| {
        let mut scene = Scene::new(AudioReflectSettings::default(), 0.0);
        let voice = scene.play(&clip(), SOURCE, true);
        let small = ReflectionLimits {
            delay_frames: if grow { 1_024 } else { 8_192 },
            ..limits()
        };
        prepare(&scene.run, storage(small));
        set_taps(&scene.run, voice, &[tap(700), tap(31)]);
        scene.run.render(1_111);
        if grow {
            prepare(
                &scene.run,
                storage(ReflectionLimits {
                    delay_frames: 8_192,
                    ..limits()
                }),
            );
        }
        scene.run.render(1_111);
        std::mem::take(&mut scene.run.samples)
    };
    assert_eq!(bits(&render(true)), bits(&render(false)));
}

#[test]
fn storage_that_cannot_hold_this_mixer_stays_out() {
    let reference = bits(&plain_render(|_, _| {}));
    let held = plain_render(|scene, voice| {
        prepare(&scene.run, storage(limits()));
        set_taps(&scene.run, voice, &[tap(7)]);
    });
    assert_ne!(
        bits(&held),
        reference,
        "the tap sounds in storage that fits"
    );
    for refused in [
        ReflectionLimits {
            slots: 1,
            ..limits()
        },
        ReflectionLimits {
            max_frames: 16,
            ..limits()
        },
    ] {
        let rendered = plain_render(|scene, voice| {
            prepare(&scene.run, storage(refused));
            set_taps(&scene.run, voice, &[tap(7)]);
        });
        assert_eq!(bits(&rendered), reference);
    }
}

#[test]
fn storage_that_would_drop_taps_stays_out() {
    let taps = [tap(7), tap(11), tap(300)];
    let held = plain_render(|scene, voice| {
        prepare(&scene.run, storage(limits()));
        set_taps(&scene.run, voice, &taps);
    });
    for smaller in [
        ReflectionLimits {
            taps: 1,
            ..limits()
        },
        ReflectionLimits {
            delay_frames: 16,
            ..limits()
        },
        ReflectionLimits {
            entries: 1,
            ..limits()
        },
    ] {
        let rendered = plain_render(|scene, voice| {
            prepare(&scene.run, storage(limits()));
            prepare(&scene.run, storage(smaller));
            set_taps(&scene.run, voice, &taps);
        });
        assert_eq!(bits(&rendered), bits(&held));
    }
}

/// The block's last frame: the sum a steady source settles on.
fn settled(scene: &Scene) -> (f32, f32) {
    let last = scene.run.samples.len() / 2 - 1;
    at(&scene.run.samples, last)
}

#[test]
fn a_voice_that_loses_its_slot_and_comes_back_still_has_its_taps() {
    let voices = AudioConfig {
        physical_voices: 1,
        virtual_voices: 2,
        ..config()
    };
    let direct = {
        let mut scene = Scene::with_config(voices.clone(), AudioReflectSettings::default(), 0.0);
        scene.play(&steady(), SOURCE, true);
        scene.run.render(512);
        settled(&scene)
    };
    let mut scene = Scene::with_config(voices, AudioReflectSettings::default(), 0.0);
    let voice = scene.play(&steady(), SOURCE, true);
    prepare(
        &scene.run,
        storage(ReflectionLimits {
            slots: 1,
            ..limits()
        }),
    );
    set_taps(&scene.run, voice, &[tap(32)]);
    scene.run.render(512);
    let with_tap = settled(&scene);
    assert!(magnitude(with_tap) > magnitude(direct) * 1.01);

    let louder = scene
        .run
        .audio
        .play(
            &steady(),
            &PlayOptions {
                looping: true,
                priority: 255,
                placement: Some(Placement::At3D(SOURCE)),
                attenuation: Some(ATTENUATION),
                ..Default::default()
            },
        )
        .unwrap();
    scene.run.render(512);
    assert_eq!(settled(&scene), direct, "the other voice has no taps");

    scene.run.audio.stop(louder, Fade::default()).unwrap();
    scene.run.render(1_024);
    assert_eq!(settled(&scene), with_tap);
}

const SECOND_LISTENER: Vec3 = Vec3::new(2.0, 1.0, 2.0);

/// The room's six first bounces as both listeners hear an impulse, selected
/// by `listeners`, and the taps that produced them.
fn heard_by_two(listeners: ListenerSelection) -> (Vec<f32>, Vec<VoiceTap>) {
    let mut scene = Scene::new(settings(1), 0.0);
    scene
        .run
        .audio
        .set_listener(
            1,
            Some(AudioListener {
                state: ListenerState {
                    position: SECOND_LISTENER,
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
    let voice = scene
        .run
        .audio
        .play(
            &impulse(),
            &PlayOptions {
                placement: Some(Placement::At3D(SOURCE)),
                attenuation: Some(ATTENUATION),
                listeners,
                ..Default::default()
            },
        )
        .unwrap();
    scene.update();
    let taps = scene.run.audio.voice_reflections(voice).to_vec();
    scene.run.render(2_048);
    (std::mem::take(&mut scene.run.samples), taps)
}

#[test]
fn each_listener_hears_the_reflections_of_its_own_place() {
    let images = mirrored(Vec3::ZERO, HALF, Quat::IDENTITY, SOURCE, 1);

    // The second listener alone: every tap is its own and arrives on its clock.
    let (samples, taps) = heard_by_two(ListenerSelection {
        mask: 0b10,
        blend: ListenerBlend::Nearest,
    });
    assert_eq!(taps.len(), 6);
    assert!(taps.iter().all(|tap| tap.listener == 1));
    let unit = magnitude(at(&samples, 0)) * SOURCE.distance(SECOND_LISTENER);
    for (image, bounces) in &images {
        let arrival = arrival_at(SECOND_LISTENER, *image, *bounces, 0.0);
        let wanted = arrival.gain * unit;
        let heard = magnitude(at(&samples, arrival.frame));
        assert!(
            (heard - wanted).abs() < wanted * 1e-3,
            "{heard} != {wanted}"
        );
    }

    // Both, weighted: each listener's reflections at half their level. Where two
    // arrive together their sum would need their pans, so only lone ones count.
    let (samples, taps) = heard_by_two(ListenerSelection {
        mask: 0b11,
        blend: ListenerBlend::Weighted,
    });
    assert_eq!(taps.len(), 12);
    assert_eq!(taps.iter().filter(|tap| tap.listener == 1).count(), 6);
    let arrivals: Vec<_> = [LISTENER, SECOND_LISTENER]
        .into_iter()
        .flat_map(|listener| {
            images
                .iter()
                .map(move |(image, bounces)| arrival_at(listener, *image, *bounces, 0.0))
        })
        .collect();
    let lone: Vec<_> = arrivals
        .iter()
        .filter(|arrival| {
            arrivals
                .iter()
                .filter(|other| other.frame == arrival.frame)
                .count()
                == 1
        })
        .collect();
    assert!(lone.len() >= 8, "{}", lone.len());
    for arrival in lone {
        let wanted = arrival.gain * unit * 0.5;
        let heard = magnitude(at(&samples, arrival.frame));
        assert!(
            (heard - wanted).abs() < wanted * 1e-3,
            "{heard} != {wanted}"
        );
    }
}

#[test]
fn a_speaker_layout_pans_a_tap_as_it_pans_the_direct_sound() {
    let layout = SpeakerLayout::surround_7_1_4();
    let channels = layout.channels();
    let config = AudioConfig {
        mix_layout: Some(layout),
        buffer_size: 64,
        physical_voices: 1,
        virtual_voices: 1,
        spatializer: Spatializer::Panning,
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let mut audio = AudioState::new(sender, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    engine.clock = audio.clock_handle();
    let source = Vec3::new(1.0, 0.5, 2.0);
    let voice = audio
        .play(
            &impulse(),
            &PlayOptions {
                placement: Some(Placement::At3D(source)),
                attenuation: Some(ATTENUATION),
                ..Default::default()
            },
        )
        .unwrap();
    // A mirrored source three times as far along the same ray: the same pan.
    let tap = VoiceTap {
        id: 1,
        listener: 0,
        path: VoicePath {
            gain: 0.5,
            offset: source * 2.0,
            ..Default::default()
        },
        delay_frames: 100,
    };
    audio
        .try_send(AudioCommand::Reflect(ReflectCommand::Prepare {
            storage: Box::new(storage(ReflectionLimits {
                slots: 1,
                ..limits()
            })),
        }))
        .unwrap();
    audio
        .try_send(AudioCommand::Reflect(ReflectCommand::SetVoiceTaps {
            voice_id: voice,
            taps: Box::new([tap]),
        }))
        .unwrap();
    let mut output = vec![0.0; 128 * channels];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        while let Ok(command) = receiver.try_recv() {
            engine.apply_command(command).unwrap();
        }
        engine.render(&mut output, 128, channels, 48_000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));

    let direct = &output[..channels];
    let delayed = &output[100 * channels..101 * channels];
    assert!(direct.iter().filter(|sample| **sample != 0.0).count() > 1);
    for (channel, (direct, delayed)) in direct.iter().zip(delayed).enumerate() {
        let wanted = direct * 0.5 / 3.0;
        assert!(
            (delayed - wanted).abs() < 1e-5,
            "channel {channel}: {delayed} != {wanted}"
        );
    }
}

#[test]
fn a_full_voice_table_makes_room_when_a_voice_has_gone() {
    let mut scene = Scene::new(AudioReflectSettings::default(), 0.0);
    prepare(
        &scene.run,
        storage(ReflectionLimits {
            entries: 1,
            ..limits()
        }),
    );
    let first = scene.play(&impulse(), SOURCE, false);
    set_taps(&scene.run, first, &[tap(16)]);
    scene.run.render(256);
    assert_eq!(scene.run.audio.voice_state(first), VoiceState::Inactive);

    let second = scene.play(&impulse(), SOURCE, false);
    set_taps(&scene.run, second, &[tap(16)]);
    scene.run.samples.clear();
    scene.run.render(64);
    assert!(magnitude(at(&scene.run.samples, 16)) > 0.0);
}

#[test]
fn inspection_and_live_edits_read_and_set_the_settings() {
    let mut scene = Scene::new(settings(1), 0.0);
    let voice = scene.play(&clip(), SOURCE, true);
    let mut mixer = AudioMixer::new(scene.run.audio.mixer_parts(), &config()).unwrap();
    let before = AudioInspection::capture(&scene.run.audio, &mixer, None, None);
    assert!(before.reflect.is_none());
    scene.update();
    let inspection = AudioInspection::capture(&scene.run.audio, &mixer, None, None);
    let reflect = inspection.reflect.unwrap();
    assert_eq!(reflect.settings, settings(1));
    assert_eq!(reflect.voices.len(), 1);
    assert_eq!(reflect.voices[0].voice, voice);
    assert_eq!(reflect.voices[0].taps.len(), 6);

    let edit: crate::live_update::AudioLiveEdit = serde_json::from_value(serde_json::json!({
        "operation": "reflect",
        "edit": {
            "operation": "settings",
            "settings": { "enabled": true, "max_order": 3, "level_db": -3.0 },
        },
    }))
    .unwrap();
    let result = edit.apply(&mut crate::live_update::AudioLiveContext {
        audio: &mut scene.run.audio,
        mixer: &mut mixer,
        events: None,
        beat: None,
        input: None,
        processors: None,
        capture: None,
    });
    assert!(matches!(
        result,
        Ok(crate::live_update::AudioLiveEditResult::Accepted)
    ));
    assert_eq!(scene.run.audio.reflection_settings().max_order, 3);

    let broken: crate::live_update::AudioLiveEdit = serde_json::from_value(serde_json::json!({
        "operation": "reflect",
        "edit": {
            "operation": "settings",
            "settings": { "enabled": true, "max_order": 9 },
        },
    }))
    .unwrap();
    assert!(
        broken
            .apply(&mut crate::live_update::AudioLiveContext {
                audio: &mut scene.run.audio,
                mixer: &mut mixer,
                events: None,
                beat: None,
                input: None,
                processors: None,
                capture: None,
            })
            .is_err()
    );
    assert_eq!(scene.run.audio.reflection_settings().max_order, 3);
}

#[test]
fn a_tap_that_makes_no_sense_does_not_replay() {
    for tap in [
        VoiceTap {
            listener: 8,
            ..tap(1)
        },
        VoiceTap {
            path: VoicePath {
                gain: f32::NAN,
                ..Default::default()
            },
            ..tap(1)
        },
        VoiceTap {
            path: VoicePath {
                gain: 1.0,
                offset: Vec3::splat(f32::INFINITY),
                ..Default::default()
            },
            ..tap(1)
        },
    ] {
        assert!(tap.validate().is_err());
    }
    assert!(tap(1).validate().is_ok());
}

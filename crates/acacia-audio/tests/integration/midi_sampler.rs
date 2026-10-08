use std::ptr::null;

use acacia_app::App;
use acacia_audio::{
    AudioCommand, AudioConfig, AudioPlugin, AudioState, MidiSamplerOptions, VoiceId, ffi::*,
};
use acacia_loader::AssetLoaderPlugin;
use acacia_scripting_core::{
    FfiEntity, FfiMidiInstrument, FfiMidiRegion, FfiMidiSampleOptions, FfiMidiSamplerOptions,
    FfiMidiSamplerStatus, StatusCode,
    abi::{In, Out},
    assets::release_asset_handle,
    ffi::{
        entity::acacia_entity_create,
        world_ptr::{WorldScope, enter_world},
    },
};

use super::midi_bank::{NO_INSTRUMENT, NO_REGION, NO_SAMPLE_OPTIONS, articulation};
use super::support::{independent_memory, kept, written};

/// Status no export writes: its 99 messages show a failed call left it alone.
const NO_STATUS: FfiMidiSamplerStatus = FfiMidiSamplerStatus {
    position_frames: 0,
    loop_count: 0,
    active_notes: 0,
    pending_messages: 0,
    messages: 99,
    unsupported_messages: 0,
    malformed_messages: 0,
    oversized_messages: 0,
    stolen_notes: 0,
    dropped_notes: 0,
    unmapped_notes: 0,
    rejected_messages: 0,
    late_messages: 0,
};

struct Handle(u64);
impl Drop for Handle {
    fn drop(&mut self) {
        assert_eq!(acacia_audio_midi_release(self.0), StatusCode::Ok);
    }
}

/// The default sampler configuration in its ABI form.
fn defaults() -> FfiMidiSamplerOptions {
    let value = MidiSamplerOptions::default();
    FfiMidiSamplerOptions {
        max_voices: value.max_voices,
        drum_channels: value.drum_channels,
        device_id: value.device_id,
        looping: u8::from(value.looping),
        reserved: 0,
        queue_capacity: value.queue.capacity,
        queue_max_bytes: value.queue.max_bytes,
        max_message_bytes: value.max_message_bytes,
    }
}

fn bank() -> Handle {
    let pcm: Vec<_> = (0..64)
        .map(|i| (i as f32 * std::f32::consts::TAU / 64.0).sin() * 0.25)
        .collect();
    let mut uuid = [0; 16];
    let sample = written(|out| {
        // SAFETY: `pcm` is a live slice of the length passed with it.
        unsafe {
            acacia_audio_clip_buffered(
                pcm.as_ptr(),
                pcm.len() as u32,
                48_000,
                1,
                Out::from(&mut uuid),
                out,
            )
        }
    })
    .unwrap();
    let instrument = FfiMidiInstrument {
        articulation: articulation(),
        region_count: 1,
        ..NO_INSTRUMENT
    };
    let region = FfiMidiRegion {
        key_high: 127,
        velocity_high: 127,
        sample_options: FfiMidiSampleOptions {
            root_key: 60,
            looping: 1,
            loop_length: 64,
            ..NO_SAMPLE_OPTIONS
        },
        ..NO_REGION
    };
    let bank = written(|out| {
        // SAFETY: each array is one live value and the names are null with
        // zero length.
        unsafe {
            acacia_audio_midi_bank_create(
                independent_memory().0,
                &sample,
                1,
                &instrument,
                1,
                &region,
                1,
                null(),
                0,
                None,
                out,
            )
        }
    });
    release_asset_handle(sample).unwrap();
    Handle(bank.unwrap())
}

fn timeline() -> Handle {
    let bytes =
        b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x7f\x01\x80\x3c\0\x01\xff\x2f\0";
    let memory = independent_memory();
    let length = bytes.len() as i32;
    let file = written(|out| {
        // SAFETY: `bytes` is a live slice of the length passed with it.
        unsafe { acacia_audio_midi_file_parse(memory.0, bytes.as_ptr(), length, 4096, 64, 1, out) }
    })
    .map(Handle)
    .unwrap();
    let timeline = written(|out| acacia_audio_midi_file_timeline_create(file.0, 0, 48_000, out));
    Handle(timeline.unwrap())
}

fn app() -> App {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioConfig::default());
    app.add_plugin(AudioPlugin::without_output());
    app
}

/// Start `sampler` with default play options, no spatializer and no preset.
fn start(
    bank: u64,
    timeline: u64,
    sampler: In<'_, FfiMidiSamplerOptions>,
    out: Out<'_, u32>,
) -> StatusCode {
    // SAFETY: the spatializer name and the markers are null with zero lengths.
    unsafe {
        acacia_audio_play_midi(
            bank,
            timeline,
            sampler,
            None,
            null(),
            0,
            None,
            null(),
            0,
            None,
            None,
            None,
            out,
        )
    }
}

fn play(bank: &Handle, timeline: u64, sampler: &FfiMidiSamplerOptions) -> u32 {
    written(|out| start(bank.0, timeline, Some(sampler), out)).unwrap()
}

fn play_at(bank: u64, dimension: u8, x: f32, out: Out<'_, u32>) -> StatusCode {
    // SAFETY: the spatializer name and the markers are null with zero lengths.
    unsafe {
        acacia_audio_play_midi_at(
            bank,
            0,
            Some(&defaults()),
            None,
            null(),
            0,
            None,
            null(),
            0,
            None,
            None,
            None,
            dimension,
            x,
            2.0,
            3.0,
            out,
        )
    }
}

fn play_attached(bank: u64, entity: FfiEntity, out: Out<'_, u32>) -> StatusCode {
    // SAFETY: the spatializer name and the markers are null with zero lengths.
    unsafe {
        acacia_audio_play_midi_attached(
            bank,
            0,
            Some(&defaults()),
            None,
            null(),
            0,
            None,
            null(),
            0,
            None,
            None,
            None,
            entity,
            3,
            out,
        )
    }
}

fn monitor(voice: u32) -> Handle {
    Handle(written(|out| acacia_audio_voice_midi_monitor_create(voice, out)).unwrap())
}

fn status(monitor: &Handle) -> FfiMidiSamplerStatus {
    let (code, status) = kept(NO_STATUS, |out| {
        acacia_audio_midi_monitor_read(monitor.0, out)
    });
    assert_eq!(code, StatusCode::Ok);
    status
}

fn sampler(voice: u32) -> FfiMidiSamplerOptions {
    let (code, sampler) = kept(defaults(), |out| {
        acacia_audio_voice_get_midi_sampler(voice, out)
    });
    assert_eq!(code, StatusCode::Ok);
    sampler
}

fn send(voice: u32, kind: u8, time: u64, bytes: &[u8]) -> StatusCode {
    // SAFETY: `bytes` is a live slice of the length passed with it.
    unsafe { acacia_audio_voice_send_midi(voice, kind, time, bytes.as_ptr(), bytes.len() as i32) }
}

fn render(scope: &mut WorldScope, frames: usize) -> Vec<f32> {
    scope.with_mut(|world| world.resource::<AudioState>().render(frames).unwrap())
}

#[test]
fn midi_sampler_live_audio_owns_bank_and_monitor_survives_runtime() {
    let mut app = app();
    let (monitor, ended) = enter_world(&mut app.world, |scope| {
        let bank = bank();
        let options = FfiMidiSamplerOptions {
            max_voices: 4,
            drum_channels: 0,
            device_id: 17,
            ..defaults()
        };
        let voice = play(&bank, 0, &options);
        let monitor = monitor(voice);
        drop(bank);
        assert_eq!(sampler(voice), options);
        assert_eq!(send(voice, 0, 64, &[0x90, 60, 127]), StatusCode::Ok);
        assert!(render(scope, 64).iter().all(|v| *v == 0.0));
        assert_eq!(status(&monitor).pending_messages, 1);
        assert!(render(scope, 128).iter().any(|v| v.abs() > 0.001));
        assert_eq!(
            (status(&monitor).active_notes, status(&monitor).messages),
            (1, 1)
        );
        assert_eq!(send(voice, 0, 1000, &[0x90, 62, 127]), StatusCode::Ok);
        assert_eq!(
            acacia_audio_voice_clear_midi_messages(voice),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_voice_key_off(voice), StatusCode::Ok);
        render(scope, 1024);
        let ended = status(&monitor);
        assert_eq!(
            (ended.active_notes, ended.pending_messages, ended.messages),
            (0, 0, 1)
        );
        (monitor, ended)
    })
    .expect("no world is bound");
    drop(app);
    assert_eq!(status(&monitor), ended);
    let stale = monitor.0;
    drop(monitor);
    assert_eq!(
        kept(ended, |out| acacia_audio_midi_monitor_read(stale, out)),
        (StatusCode::InvalidArgument, ended)
    );
}

#[test]
fn midi_sampler_file_transport_keeps_monitor_across_seek_and_handle_release() {
    let mut app = app();
    enter_world(&mut app.world, |scope| {
        let (bank, timeline) = (bank(), timeline());
        let options = FfiMidiSamplerOptions {
            looping: 1,
            ..defaults()
        };
        let voice = play(&bank, timeline.0, &options);
        let retained = monitor(voice);
        drop((bank, timeline));
        assert!(render(scope, 600).iter().any(|v| v.abs() > 0.001));
        assert_eq!(status(&retained).loop_count, 1);
        assert_eq!(acacia_audio_voice_pause(voice), StatusCode::Ok);
        render(scope, 1);
        let paused = status(&retained);
        assert!(render(scope, 600).iter().all(|v| *v == 0.0));
        assert_eq!(status(&retained), paused);
        assert_eq!(
            acacia_audio_voice_set_midi_looping(voice, 0),
            StatusCode::Ok
        );
        assert_eq!(sampler(voice).looping, 0);
        assert_eq!(acacia_audio_voice_seek_midi(voice, 125), StatusCode::Ok);
        assert_eq!(acacia_audio_voice_resume(voice), StatusCode::Ok);
        assert!(render(scope, 1024).iter().any(|v| v.abs() > 0.001));
        let ended = status(&retained);
        assert_eq!(ended.active_notes, 0);
        assert!(ended.position_frames >= 500);
        assert_eq!(
            acacia_audio_voice_seek_midi(voice, 501),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn midi_sampler_musical_input_retimes_and_survives_schedule_release() {
    let mut app = app();
    enter_world(&mut app.world, |scope| {
        let bank = bank();
        let voice = play(&bank, 0, &defaults());
        let monitor = monitor(voice);
        let beat = written(|out| acacia_audio_clock_schedule_beat(0.01, out)).unwrap();
        assert_eq!(send(voice, 1, beat, &[0x90, 60, 127]), StatusCode::Ok);
        assert_eq!(acacia_audio_schedule_release(beat), StatusCode::Ok);
        assert_eq!(acacia_audio_clock_set_bpm(60.0), StatusCode::Ok);
        assert!(render(scope, 480).iter().all(|v| *v == 0.0));
        assert_eq!(status(&monitor).messages, 0);
        assert!(render(scope, 64).iter().any(|v| v.abs() > 0.001));
        assert_eq!(
            (status(&monitor).messages, status(&monitor).late_messages),
            (1, 0)
        );
    })
    .expect("no world is bound");
}

#[test]
fn midi_sampler_failed_controls_preserve_options_and_queue() {
    let (mut world, rx) = super::support::audio_world_with_queue_capacity(1);
    rx.try_iter().for_each(drop);
    enter_world(&mut world, |_| {
        let (bank, timeline) = (bank(), timeline());
        let options = defaults();
        let voice = play(&bank, timeline.0, &options);
        assert_eq!(
            acacia_audio_voice_set_midi_looping(voice, 1),
            StatusCode::PoolFull
        );
        assert_eq!(acacia_audio_voice_seek_midi(voice, 0), StatusCode::PoolFull);
        assert_eq!(send(voice, 0, 0, &[0x90, 60, 127]), StatusCode::PoolFull);
        assert_eq!(
            acacia_audio_voice_clear_midi_messages(voice),
            StatusCode::PoolFull
        );
        assert_eq!(sampler(voice), options);
        assert!(matches!(rx.recv().unwrap(), AudioCommand::PlayMidi { .. }));
        assert_eq!(
            acacia_audio_voice_set_midi_looping(voice, 1),
            StatusCode::Ok
        );
        assert!(matches!(
            rx.recv().unwrap(),
            AudioCommand::SetMidiLooping { looping: true, .. }
        ));
        assert_eq!(sampler(voice).looping, 1);
        assert_eq!(
            acacia_audio_voice_set_midi_looping(voice, 2),
            StatusCode::InvalidArgument
        );
        for (kind, time, bytes) in [
            (2, 0, &[0x90, 60, 127][..]),
            (1, 0, &[0x90, 60, 127][..]),
            (0, 0, &[0x90, 60][..]),
        ] {
            assert_eq!(send(voice, kind, time, bytes), StatusCode::InvalidArgument);
        }
        assert!(rx.is_empty());
    })
    .expect("no world is bound");
}

#[test]
fn midi_sampler_invalid_pointers_handles_and_limits_leave_voice_output_unchanged() {
    let mut app = app();
    enter_world(&mut app.world, |_| {
        let (bank, timeline) = (bank(), timeline());
        let options = defaults();
        for invalid in [
            FfiMidiSamplerOptions {
                max_voices: 0,
                ..options
            },
            FfiMidiSamplerOptions {
                max_voices: 257,
                ..options
            },
            FfiMidiSamplerOptions {
                device_id: 127,
                ..options
            },
            FfiMidiSamplerOptions {
                looping: 2,
                ..options
            },
            FfiMidiSamplerOptions {
                reserved: 1,
                ..options
            },
            FfiMidiSamplerOptions {
                queue_capacity: 0,
                ..options
            },
            FfiMidiSamplerOptions {
                queue_max_bytes: 0,
                ..options
            },
            FfiMidiSamplerOptions {
                max_message_bytes: 2,
                ..options
            },
            FfiMidiSamplerOptions {
                max_message_bytes: 1_048_576,
                ..options
            },
        ] {
            assert_eq!(
                kept(99, |out| start(bank.0, 0, Some(&invalid), out)),
                (StatusCode::InvalidArgument, 99)
            );
        }
        for (bank_id, timeline_id, sampler) in [
            (bank.0, 0, None),
            (timeline.0, 0, Some(&options)),
            (bank.0, bank.0, Some(&options)),
            (0, 0, Some(&options)),
        ] {
            assert_eq!(
                kept(99, |out| start(bank_id, timeline_id, sampler, out)),
                (StatusCode::InvalidArgument, 99)
            );
        }
        assert_eq!(
            start(bank.0, 0, Some(&options), Out::null()),
            StatusCode::InvalidArgument
        );
        let looping = FfiMidiSamplerOptions {
            looping: 1,
            ..options
        };
        assert_eq!(
            kept(99, |out| start(bank.0, 0, Some(&looping), out)),
            (StatusCode::InvalidArgument, 99)
        );
        let voice = play(&bank, 0, &options);
        assert_eq!(
            acacia_audio_voice_seek_midi(voice, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_set_midi_looping(voice, 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_voice_midi_monitor_create(voice, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            kept(NO_STATUS, |out| acacia_audio_midi_monitor_read(bank.0, out)),
            (StatusCode::InvalidArgument, NO_STATUS)
        );
    })
    .expect("no world is bound");
}

#[test]
fn midi_sampler_spatial_creation_and_attachment_reject_invalid_placement() {
    let (mut world, rx) = super::support::source_world();
    let voice = enter_world(&mut world, |scope| {
        let bank = bank();
        let mut voice = 99;
        for dimension in [2, 3] {
            assert_eq!(
                play_at(bank.0, dimension, 1.0, Out::from(&mut voice)),
                StatusCode::Ok
            );
            assert!(matches!(rx.recv().unwrap(), AudioCommand::PlayMidi { .. }));
        }
        for (dimension, x) in [(1, 0.0), (2, f32::NAN), (3, f32::INFINITY)] {
            assert_eq!(
                kept(voice, |out| play_at(bank.0, dimension, x, out)),
                (StatusCode::InvalidArgument, voice)
            );
            assert!(rx.is_empty());
        }
        let entity = acacia_entity_create();
        assert_eq!(
            kept(voice, |out| play_attached(bank.0, entity, out)),
            (StatusCode::InvalidArgument, voice)
        );
        scope.with_mut(|world| {
            world.add_component(
                acacia_core::Entity::from(entity),
                acacia_ecs::GlobalTransform3D::default(),
            );
        });
        assert_eq!(
            play_attached(bank.0, entity, Out::from(&mut voice)),
            StatusCode::Ok
        );
        voice
    })
    .expect("no world is bound");
    assert_eq!(
        world
            .resource::<AudioState>()
            .tracked_audio_sources
            .values()
            .next()
            .unwrap(),
        &[VoiceId(voice)]
    );
}

#[test]
fn midi_sampler_budget_refusal_preserves_seek_and_existing_monitor() {
    let mut app = app();
    enter_world(&mut app.world, |scope| {
        let (bank, timeline) = (bank(), timeline());
        let options = FfiMidiSamplerOptions {
            max_voices: 2,
            ..defaults()
        };
        let voice = play(&bank, timeline.0, &options);
        let monitor = monitor(voice);
        render(scope, 32);
        let before = status(&monitor);
        let memory = scope.with_mut(|world| world.resource::<AudioState>().memory());
        let dsp = acacia_audio::AudioMemoryCategory::Dsp;
        let bytes = memory.usage(Some(dsp)).reserved_bytes;
        let handle = super::support::runtime_memory();
        assert_eq!(
            acacia_audio_set_memory_limit(handle.0, dsp as i32, bytes),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_voice_seek_midi(voice, 0), StatusCode::PoolFull);
        assert_eq!(status(&monitor), before);
        assert_eq!(memory.usage(Some(dsp)).reserved_bytes, bytes);
        assert!(render(scope, 32).iter().any(|sample| sample.abs() > 0.001));
        assert_eq!(
            status(&monitor).position_frames,
            before.position_frames + 32
        );
        assert_eq!(
            acacia_audio_set_memory_limit(handle.0, dsp as i32, u64::MAX),
            StatusCode::Ok
        );
        assert_eq!(acacia_audio_voice_seek_midi(voice, 0), StatusCode::Ok);
        render(scope, 512);
        assert!(status(&monitor).position_frames > 0);
    })
    .expect("no world is bound");
}

#[test]
fn midi_sampler_message_admission_holds_budget_after_dispatch_until_reclaim() {
    let mut app = app();
    let category = acacia_audio::AudioMemoryCategory::Dsp;
    let (memory, monitor, baseline, bank) = enter_world(&mut app.world, |scope| {
        let bank = bank();
        let options = FfiMidiSamplerOptions {
            max_voices: 2,
            ..defaults()
        };
        let voice = play(&bank, 0, &options);
        let monitor = monitor(voice);
        render(scope, 32);
        let memory = scope.with_mut(|world| world.resource::<AudioState>().memory());
        let baseline = memory.usage(Some(category)).reserved_bytes;
        let owner = super::support::runtime_memory();
        assert_eq!(
            acacia_audio_set_memory_limit(owner.0, category as i32, baseline + 2),
            StatusCode::Ok
        );
        assert_eq!(send(voice, 0, 32, &[0x90, 60, 127]), StatusCode::PoolFull);
        assert_eq!(status(&monitor).pending_messages, 0);
        assert_eq!(memory.usage(Some(category)).reserved_bytes, baseline);
        assert_eq!(
            acacia_audio_set_memory_limit(owner.0, category as i32, baseline + 3),
            StatusCode::Ok
        );
        assert_eq!(send(voice, 0, 32, &[0x90, 60, 127]), StatusCode::Ok);
        assert_eq!(memory.usage(Some(category)).reserved_bytes, baseline + 3);
        render(scope, 32);
        assert_eq!(status(&monitor).messages, 1);
        assert_eq!(status(&monitor).pending_messages, 0);
        assert_eq!(memory.usage(Some(category)).reserved_bytes, baseline + 3);
        assert_eq!(
            acacia_audio_voice_clear_midi_messages(voice),
            StatusCode::Ok
        );
        render(scope, 32);
        assert_eq!(memory.usage(Some(category)).reserved_bytes, baseline + 3);
        assert_eq!(send(voice, 0, 96, &[0x80, 60, 0]), StatusCode::PoolFull);
        (memory, monitor, baseline, bank)
    })
    .expect("no world is bound");
    drop(app);
    let monitor_bytes = memory.usage(Some(category)).reserved_bytes;
    assert!(monitor_bytes > 0 && monitor_bytes < baseline);
    assert_eq!(status(&monitor).messages, 1);
    drop(monitor);
    let sample_records = memory.usage(Some(category)).reserved_bytes;
    assert!(sample_records > 0 && sample_records < monitor_bytes);
    assert!(memory.samples().pcm_bytes > 0);
    drop(bank);
    assert_eq!(memory.usage(Some(category)).reserved_bytes, 0);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

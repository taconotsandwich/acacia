use crate::*;
use acacia_audio_clock::Fade;
use acacia_audio_core::{
    BusId, VoiceId, channels::Speaker, channels::SpeakerLayout, clip::AudioClip,
    clip::AudioClipData,
};

use acacia_audio_effects::dsp::DspEffectConfig;
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig, state::options::PlayOptions};
use acacia_audio_pcm::AudioPcmOptions;
use acacia_audio_pcm::recording::AudioRecordingOptions;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::Arc;

struct Harness {
    audio: AudioState,
    engine: MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
}

#[test]
fn voice_and_bus_takes_preserve_the_mix_layout_and_channel_order() {
    for layout in [
        SpeakerLayout::new(vec![Speaker::FrontRight, Speaker::FrontLeft]).unwrap(),
        SpeakerLayout::surround_7_1_4(),
        SpeakerLayout::discrete(64).unwrap(),
    ] {
        let channels = layout.channels();
        let config = AudioConfig {
            buffer_size: 8,
            mix_layout: Some(layout.clone()),
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(16);
        let mut audio = AudioState::new(sender, &config);
        let mut control = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let mut engine = MixerEngine::new_from_config(&config);
        let samples: Vec<f32> = (0..8)
            .flat_map(|_| (0..channels).map(|c| (c + 1) as f32 / 128.0))
            .collect();
        let source =
            AudioClip::buffered(samples.into(), 48_000, channels as u16, 8, 8.0 / 48_000.0)
                .with_speaker_layout(layout.clone())
                .unwrap();
        let voice = audio.play(&source, &PlayOptions::default()).unwrap();
        let options = AudioRecordingOptions { max_frames: 8 };
        let voice_take = audio.start_voice_recording(voice, options).unwrap();
        let bus_take = control.start_recording(BusId(0), options).unwrap();
        let mut output = vec![0.0; 8 * channels];
        let operations = measure_memory_operations(|| {
            while let Ok(command) = receiver.try_recv() {
                engine.apply_command(command).unwrap();
            }
            engine.render(&mut output, 8, channels, 48_000);
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert!(output.iter().any(|value| *value > 0.0));
        for take in [voice_take, bus_take] {
            let recorded = take.finish();
            assert_eq!(recorded.clip.speaker_layout().unwrap(), layout);
            let AudioClipData::Buffer(pcm) = &recorded.clip.data else {
                panic!("recording PCM")
            };
            assert_eq!(&**pcm, output);
        }
    }
}
impl Harness {
    fn new() -> Self {
        let config = AudioConfig {
            sample_rate: 1000,
            buffer_size: 4,
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(32);
        let audio = AudioState::new(sender, &config);
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        Self {
            audio,
            engine,
            receiver,
        }
    }
    fn play(&mut self, frames: usize, options: PlayOptions) -> VoiceId {
        self.audio
            .play(
                &AudioClip::buffered(
                    Arc::from(vec![1.0; frames]),
                    1000,
                    1,
                    frames as u64,
                    frames as f64 / 1000.0,
                ),
                &options,
            )
            .unwrap()
    }
    fn drain(&mut self) {
        while let Ok(command) = self.receiver.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
    }
    fn render(&mut self, frames: usize) {
        self.drain();
        let mut output = [0.0; 32];
        self.engine
            .render(&mut output[..frames * 2], frames, 2, 1000);
        self.engine.advance_clock(frames as u64);
    }
}

#[test]
fn voice_and_bus_recordings_share_tap_slots_and_keep_their_distinct_mix_points() {
    let mut h = Harness::new();
    let voice = h.play(
        4,
        PlayOptions {
            pan: 1.0,
            ..Default::default()
        },
    );
    let config = AudioConfig {
        sample_rate: 1000,
        buffer_size: 4,
        ..Default::default()
    };
    let mut mixer = AudioMixer::new(h.audio.mixer_parts(), &config).unwrap();
    let options = AudioRecordingOptions { max_frames: 8 };
    let voice_take = h.audio.start_voice_recording(voice, options).unwrap();
    let bus_take = mixer.start_recording(BusId(0), options).unwrap();
    h.engine
        .apply_command(AudioCommand::SetBusVolume {
            bus: BusId(0),
            volume: 0.5,
            fade: Fade::NONE,
        })
        .unwrap();
    h.render(4);
    let voice_take = voice_take.finish();
    let bus_take = bus_take.finish();
    let AudioClipData::Buffer(voice_pcm) = voice_take.clip.data else {
        panic!("voice take")
    };
    let AudioClipData::Buffer(bus_pcm) = bus_take.clip.data else {
        panic!("bus take")
    };
    assert!(voice_take.status.finished && bus_take.status.finished);
    assert_eq!(voice_pcm.len(), bus_pcm.len());
    for (voice, bus) in voice_pcm.iter().zip(bus_pcm.iter()) {
        assert!((voice * 0.5 - bus).abs() < 1e-6);
    }
    assert!(voice_pcm.iter().any(|value| *value > 0.0));
}

#[test]
fn voice_pcm_is_isolated_after_effects_gain_and_pan_before_bus_volume() {
    let mut h = Harness::new();
    let voice = h.play(
        16,
        PlayOptions {
            pan: 1.0,
            volume: 0.5,
            ..Default::default()
        },
    );
    h.play(
        16,
        PlayOptions {
            pan: -1.0,
            volume: 4.0,
            ..Default::default()
        },
    );
    h.audio
        .add_effect(voice, &DspEffectConfig::Gain { gain_db: -6.0206 })
        .unwrap();
    h.engine
        .apply_command(AudioCommand::SetBusVolume {
            bus: BusId(0),
            volume: 0.1,
            fade: Fade::NONE,
        })
        .unwrap();
    let mut first = h
        .audio
        .subscribe_pcm(voice, AudioPcmOptions::default())
        .unwrap();
    let mut second = h
        .audio
        .subscribe_pcm(voice, AudioPcmOptions::default())
        .unwrap();
    h.drain();
    let mut out = [0.0; 8];
    let operations = measure_memory_operations(|| h.engine.render(&mut out, 4, 2, 1000));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(first.read(&mut out).unwrap().frames, 4);
    for frame in out.as_chunks::<2>().0 {
        assert!(frame[0].abs() < 1e-6);
        assert!((frame[1] - 0.25).abs() < 1e-6);
    }
    assert_eq!(second.status().available_frames, 4);
    first.stop();
    h.audio.reap_pcm();
    let removal = h.receiver.try_recv().unwrap();
    let operations = measure_memory_operations(|| h.engine.apply_command(removal).unwrap());
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    h.engine.drain_reclaims();
    assert_eq!(second.read(&mut out).unwrap().frames, 4);
    assert!(!second.status().finished);
}

#[test]
fn pause_and_seek_preserve_clock_gaps_and_stop_finishes_immediately() {
    let mut h = Harness::new();
    let voice = h.play(
        16,
        PlayOptions {
            looping: true,
            ..Default::default()
        },
    );
    let mut reader = h
        .audio
        .subscribe_pcm(voice, AudioPcmOptions::default())
        .unwrap();
    h.render(4);
    assert_eq!(reader.read(&mut [0.0; 8]).unwrap().dsp_sample, 0);
    h.audio.pause(voice).unwrap();
    h.render(4);
    assert_eq!(reader.status().available_frames, 0);
    h.audio.resume(voice).unwrap();
    h.render(4);
    let resumed = reader.read(&mut [0.0; 8]).unwrap();
    assert_eq!((resumed.source_frame, resumed.dsp_sample), (4, 8));
    assert!(resumed.discontinuous);
    assert_eq!(resumed.dropped_frames, 0);
    h.audio.seek(voice, 0.0).unwrap();
    h.render(4);
    assert!(!reader.read(&mut [0.0; 8]).unwrap().discontinuous);
    assert!(reader.read(&mut [0.0; 8]).unwrap().discontinuous);
    h.audio.stop(voice, Fade::NONE).unwrap();
    h.drain();
    assert!(reader.status().finished);
    assert!(
        h.audio
            .subscribe_pcm(voice, AudioPcmOptions::default())
            .is_err()
    );
}

#[test]
fn scheduled_subscriber_starts_on_the_voice_boundary_and_keeps_the_final_partial_block() {
    let mut h = Harness::new();
    let voice = h.play(
        2,
        PlayOptions {
            start_at: Some((3).into()),
            ..Default::default()
        },
    );
    let mut reader = h
        .audio
        .subscribe_pcm(voice, AudioPcmOptions::default())
        .unwrap();
    h.render(8);
    assert!(reader.status().finished);
    let read = reader.read(&mut [0.0; 16]).unwrap();
    assert_eq!((read.frames, read.dsp_sample), (2, 3));
    assert_eq!(reader.read(&mut [0.0; 16]).unwrap().frames, 0);
}

#[test]
fn voice_subscriber_capacity_and_failed_installations_do_not_replace_live_readers() {
    let mut h = Harness::new();
    let voice = h.play(16, PlayOptions::default());
    assert!(
        h.audio
            .subscribe_pcm(VoiceId(u32::MAX), AudioPcmOptions::default())
            .is_err()
    );
    assert!(
        h.audio
            .subscribe_pcm(voice, AudioPcmOptions { capacity_frames: 0 })
            .is_err()
    );
    let readers: Vec<_> = (0..8)
        .map(|_| {
            h.audio
                .subscribe_pcm(voice, AudioPcmOptions::default())
                .unwrap()
        })
        .collect();
    assert!(
        h.audio
            .subscribe_pcm(voice, AudioPcmOptions::default())
            .is_err()
    );
    h.render(4);
    assert!(
        readers
            .iter()
            .all(|reader| reader.status().available_frames == 4)
    );
    readers[4].stop();
    let mut replacement = h
        .audio
        .subscribe_pcm(voice, AudioPcmOptions::default())
        .unwrap();
    h.render(4);
    assert_eq!(replacement.read(&mut [0.0; 8]).unwrap().dsp_sample, 4);
    assert_eq!(readers[3].status().available_frames, 8);
}

#[cfg(feature = "ffi")]
#[test]
fn managed_voice_subscriptions_share_the_reader_abi() {
    use acacia_scripting_core::abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    use acacia_scripting_core::{FfiAudioPcmRead, StatusCode};
    let mut h = Harness::new();
    let voice = h.play(4, PlayOptions::default());
    let mut world = acacia_ecs::World::new();
    world.insert_resource(h.audio);
    world.insert_resource(crate::pcm::ManagedSubscriptions::default());
    let mut info = FfiAudioPcmRead {
        source_frame: 0,
        host_time_nanos: 0,
        dsp_sample: 0,
        dropped_frames: 0,
        frames: 0,
        dsp_sample_rate: 0,
        discontinuous: 0,
        timestamp_source: 0,
    };
    let mut out = [0.0; 8];
    enter_world(&mut world, |_| {
        let mut id = 0;
        assert_eq!(
            crate::ffi::acacia_audio_voice_subscribe_pcm(voice.0, 8, Out::from(&mut id)),
            StatusCode::Ok
        );
        while let Ok(command) = h.receiver.try_recv() {
            h.engine.apply_command(command).unwrap();
        }
        h.engine.render(&mut out, 4, 2, 1000);
        assert_eq!(
            // SAFETY: `out` is writable for the 8 floats passed with it.
            unsafe {
                crate::ffi::acacia_audio_pcm_read(id, out.as_mut_ptr(), 8, Out::from(&mut info))
            },
            StatusCode::Ok
        );
        assert_eq!(crate::ffi::acacia_audio_pcm_release(id), StatusCode::Ok);
    })
    .expect("no world is bound");
    assert_eq!(info.frames, 4);
    assert!(out.iter().all(|sample| *sample > 0.0));
}

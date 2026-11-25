use super::*;
use acacia_audio_core::BusId;
use acacia_audio_device::{AudioCommandCaptureLog, AudioMixer, RecordedAudioCommand};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_scripting_core::{
    FfiAudioPcmFormat, FfiAudioPcmRead, FfiAudioPcmStatus, FfiAudioRecordingStatus,
};

#[cfg(feature = "analysis")]
#[path = "ffi_command_results/analysis.rs"]
mod analysis;
#[cfg(feature = "wav")]
#[path = "ffi_command_results/files.rs"]
mod files;

/// A recording status no call writes, to tell a written one apart.
const NO_RECORDING: FfiAudioRecordingStatus = FfiAudioRecordingStatus {
    frames: 7,
    max_frames: 7,
    dropped_frames: 7,
    discontinuities: 7,
    paused: 7,
    finished: 7,
    limit_reached: 7,
};

struct Run {
    audio: AudioState,
    control: AudioMixer,
    mixer: MixerEngine,
    rx: crossbeam_channel::Receiver<AudioCommand>,
}

impl Run {
    fn new() -> Self {
        let config = AudioConfig {
            buffer_size: 1024,
            physical_voices: 1,
            virtual_voices: 1,
            ..Default::default()
        };
        let (tx, rx) = crossbeam_channel::bounded(32);
        let audio = AudioState::new(tx, &config);
        let control = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let mut mixer = MixerEngine::new_from_config(&config);
        mixer.clock = audio.clock_handle();
        Self {
            audio,
            control,
            mixer,
            rx,
        }
    }

    fn play(&mut self) -> acacia_audio_core::VoiceId {
        let samples = (0..128)
            .map(|i| 0.5 * (std::f32::consts::TAU * 1500.0 * i as f32 / 48000.0).sin())
            .collect::<Vec<_>>();
        let clip = AudioClip::buffered(samples.into(), 48000, 1, 128, 128.0 / 48000.0);
        self.audio
            .play(
                &clip,
                &PlayOptions {
                    looping: true,
                    ..Default::default()
                },
            )
            .unwrap()
    }

    fn render(&mut self, frames: usize) {
        for command in self.rx.try_iter() {
            self.mixer.apply_command(command).unwrap();
        }
        self.mixer
            .render(&mut vec![0.0; frames * 2], frames, 2, 48000);
        self.mixer.clock.advance(frames as u64);
        self.mixer.drain_reclaims();
    }
}

fn ids(log: &AudioCommandCaptureLog) -> Vec<u64> {
    log.commands
        .iter()
        .filter_map(|record| match &record.command {
            RecordedAudioCommand::Analyzer { command } => {
                command.analyzer.as_ref().map(|analyzer| analyzer.id)
            }
            _ => None,
        })
        .collect()
}

fn replay(log: &AudioCommandCaptureLog) -> u64 {
    let bytes = serde_json::to_vec(log).unwrap();
    let mut stored = 0;
    let mut replay = 0;
    let mut memory = 0;
    assert_eq!(
        crate::device::memory::acacia_audio_memory_create(Out::from(&mut memory)),
        StatusCode::Ok
    );
    // SAFETY: `bytes` is readable for its length.
    let status = unsafe {
        acacia_audio_command_log_import(
            memory,
            bytes.as_ptr(),
            bytes.len() as u64,
            Out::from(&mut stored),
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        acacia_audio_command_replay_create(memory, stored, Out::from(&mut replay)),
        StatusCode::Ok
    );
    assert_eq!(
        crate::device::memory::acacia_audio_memory_release(memory),
        StatusCode::Ok
    );
    assert_eq!(acacia_audio_command_log_release(stored), StatusCode::Ok);
    replay
}

fn finish(replay: u64) {
    while progress(replay).finished == 0 {
        let mut output = [0.0; 674];
        let mut frames = 0;
        // SAFETY: `output` holds 674 writable floats.
        let status = unsafe {
            acacia_audio_command_replay_render(
                replay,
                output.as_mut_ptr(),
                674,
                Out::from(&mut frames),
            )
        };
        assert_eq!(status, StatusCode::Ok);
    }
}

fn fixture(name: &str, value: serde_json::Value) {
    if let Some(directory) = std::env::var_os("ACACIA_UPDATE_COMMAND_RESULT_FIXTURES") {
        std::fs::write(
            std::path::Path::new(&directory).join(name),
            serde_json::to_vec(&value).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn command_replay_pcm_and_recordings_preserve_drops_and_owned_clip_lifetimes() {
    use acacia_scripting_core::assets::{loaded_asset, release_asset_handle};
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let mut pcm = run
        .control
        .subscribe_pcm(
            BusId(0),
            acacia_audio_pcm::AudioPcmOptions {
                capacity_frames: 19,
            },
        )
        .unwrap();
    let recording = run
        .control
        .start_recording(
            BusId(0),
            acacia_audio_pcm::recording::AudioRecordingOptions { max_frames: 31 },
        )
        .unwrap();
    run.play();
    run.render(97);
    let pcm_status = pcm.status();
    assert!(pcm_status.dropped_frames > 0);
    let mut expected = [0.0; 38];
    let read = pcm.read(&mut expected).unwrap();
    assert_eq!(read.frames, 19);
    capture.stop();
    let log = capture.snapshot();
    let ids = ids(&log);
    assert_eq!(ids.len(), 2);
    let job = replay(&log);
    let mut uuid = [0u8; 16];
    let mut asset = 0;
    let mut record_status = NO_RECORDING;
    assert_eq!(
        acacia_audio_command_replay_take_recording(
            job,
            ids[1],
            Out::from(&mut uuid),
            Out::from(&mut asset),
            Out::from(&mut record_status),
        ),
        StatusCode::InvalidArgument
    );
    assert_eq!(asset, 0);
    finish(job);
    let mut format = FfiAudioPcmFormat {
        sample_rate: 7,
        channels: 7,
    };
    assert_eq!(
        acacia_audio_command_replay_get_pcm_format(job, ids[0], Out::from(&mut format)),
        1
    );
    assert_eq!((format.sample_rate, format.channels), (48000, 2));
    assert_eq!(
        acacia_audio_command_replay_get_pcm_format(job, ids[1], Out::from(&mut format)),
        0
    );
    let mut status = FfiAudioPcmStatus {
        available_frames: 7,
        dropped_frames: 7,
        finished: 7,
    };
    assert_eq!(
        acacia_audio_command_replay_get_pcm_status(job, ids[0], Out::from(&mut status)),
        1
    );
    assert_eq!(status.available_frames, pcm_status.available_frames as u64);
    assert_eq!(status.dropped_frames, pcm_status.dropped_frames);
    let mut samples = [99.0; 38];
    let mut metadata = FfiAudioPcmRead {
        source_frame: 7,
        host_time_nanos: 7,
        dsp_sample: 7,
        dropped_frames: 7,
        frames: 7,
        dsp_sample_rate: 7,
        discontinuous: 7,
        timestamp_source: 7,
    };
    // SAFETY: `samples` holds 38 writable floats.
    let result = unsafe {
        acacia_audio_command_replay_read_pcm(job, ids[0], samples.as_mut_ptr(), 38, Out::null())
    };
    assert_eq!(result, StatusCode::InvalidArgument);
    assert_eq!(samples, [99.0; 38]);
    // SAFETY: `samples` holds 38 writable floats.
    let result = unsafe {
        acacia_audio_command_replay_read_pcm(
            job,
            ids[0],
            samples.as_mut_ptr(),
            38,
            Out::from(&mut metadata),
        )
    };
    assert_eq!(result, StatusCode::Ok);
    assert_eq!(metadata.frames as usize, read.frames);
    assert_eq!(metadata.source_frame, read.source_frame);
    assert_eq!(metadata.dsp_sample, read.dsp_sample);
    assert_eq!(samples, expected);
    assert_eq!(
        acacia_audio_command_replay_get_recording_status(
            job,
            ids[1],
            Out::from(&mut record_status),
        ),
        1
    );
    assert_eq!(record_status.frames, 31);
    assert_eq!(
        acacia_audio_command_replay_take_recording(
            job,
            ids[1],
            Out::null(),
            Out::from(&mut asset),
            Out::from(&mut record_status),
        ),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_audio_command_replay_take_recording(
            job,
            ids[1],
            Out::from(&mut uuid),
            Out::from(&mut asset),
            Out::from(&mut record_status),
        ),
        StatusCode::Ok
    );
    assert_eq!(
        (
            record_status.frames,
            record_status.limit_reached,
            record_status.finished
        ),
        (31, 1, 1)
    );
    let mut absent = NO_RECORDING;
    assert_eq!(
        acacia_audio_command_replay_get_recording_status(job, ids[1], Out::from(&mut absent)),
        0
    );
    assert_eq!(absent, NO_RECORDING);
    let mut ignored = NO_RECORDING;
    assert_eq!(
        acacia_audio_command_replay_take_recording(
            job,
            ids[1],
            Out::from(&mut uuid),
            Out::from(&mut asset),
            Out::from(&mut ignored),
        ),
        StatusCode::InvalidArgument
    );
    assert_eq!(acacia_audio_command_replay_release(job), StatusCode::Ok);
    let clip = loaded_asset::<AudioClip>(asset).unwrap();
    let original = recording.finish();
    let acacia_audio_core::AudioClipData::Buffer(actual) = &clip.data else {
        panic!("buffered")
    };
    let acacia_audio_core::AudioClipData::Buffer(original_pcm) = &original.clip.data else {
        panic!("buffered")
    };
    assert_eq!(actual, original_pcm);
    fixture(
        "audio-command-recordings.json",
        serde_json::json!({
            "log": log, "ids": ids, "pcm": samples.to_vec(), "dropped": status.dropped_frames,
            "recording": original_pcm.as_ref(),
        }),
    );
    release_asset_handle(asset).unwrap();
}

use super::streams::{finish, pcm, start};
use super::*;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_mixer::command_capture::AudioCheckpointStatus;
use acacia_audio_mixer::command_capture::RecordedPendingSeek;
use acacia_audio_mixer::voice::time_stretch::TimeStretchOptions;
use acacia_audio_mixer::voice::time_stretch::TimeStretchQuality;
use acacia_audio_mixer::voice::time_stretch::processor::PreparedTimeStretchInternal;
use acacia_audio_mixer::{
    voice::stream::StreamingVoiceConsumer, voice::stream::streaming_voice,
    voice::stream::streaming_voice_with_latency,
};

fn replacement(
    stream: StreamingVoiceConsumer,
    release: Option<StreamingVoiceConsumer>,
) -> AudioCommand {
    AudioCommand::ReplaceStream {
        voice_id: VoiceId(41),
        stream,
        release,
        start_frame: 173,
        looping: true,
        loop_region: Some(173..317),
        offset_seconds: 0.031,
    }
}

fn seek(log: &mut AudioCommandCaptureLog) -> &mut RecordedPendingSeek {
    log.checkpoint
        .as_mut()
        .unwrap()
        .active
        .iter_mut()
        .flatten()
        .next()
        .unwrap()
        .voice
        .transport
        .seek
        .as_mut()
        .unwrap()
}

#[test]
fn command_capture_checkpoint_replays_pending_stream_seek_readiness_and_release() {
    for ready in [false, true] {
        for stretched in [false, true] {
            for paused in [false, true] {
                let mut run = Run::new();
                let (mut body, stream) = streaming_voice(24000, 2).unwrap();
                body.write_interleaved(&pcm(2700, 2));
                let mut command = start(41, stream);
                if let AudioCommand::PlayStream { start, .. } = &mut command
                    && stretched
                {
                    start.time_stretch = Some(
                        acacia_audio_mixer::voice::time_stretch::PreparedTimeStretch::new(
                            TimeStretchOptions {
                                tempo: 0.79,
                                transpose_semitones: 2.1,
                                quality: TimeStretchQuality::LowLatency,
                            },
                            2,
                            24000,
                            &acacia_audio_core::AudioMemory::default(),
                        )
                        .unwrap(),
                    );
                }
                run.audio.try_send(command).unwrap();
                run.render(211);
                let (mut next, stream) = streaming_voice_with_latency(24000, 2, 120).unwrap();
                let (mut tail, release) = streaming_voice(24000, 2).unwrap();
                tail.write_interleaved(&pcm(1900, 2));
                tail.finish();
                if ready {
                    next.write_interleaved(&pcm(2300, 2));
                    next.prime();
                }
                run.audio
                    .try_send(replacement(stream, Some(release)))
                    .unwrap();
                if paused {
                    run.audio
                        .try_send(AudioCommand::PauseVoice {
                            voice_id: VoiceId(41),
                        })
                        .unwrap();
                }
                run.render(if ready { 37 } else { 173 });
                assert!(
                    run.mixer
                        .active_voices
                        .get(&VoiceId(41))
                        .unwrap()
                        .pending_seek
                        .is_some(),
                    "ready={ready}, stretched={stretched}, paused={paused}"
                );
                let capture = run.audio.capture_commands(Default::default()).unwrap();
                run.samples.clear();
                run.render(23);
                if paused {
                    run.audio
                        .try_send(AudioCommand::ResumeVoice {
                            voice_id: VoiceId(41),
                        })
                        .unwrap();
                }
                run.render(117);
                if !ready {
                    next.write_interleaved(&pcm(2300, 2));
                    next.prime();
                }
                run.render(313);
                run.audio
                    .try_send(AudioCommand::KeyOffVoice {
                        voice_id: VoiceId(41),
                    })
                    .unwrap();
                next.finish();
                run.render(5711);
                let mut log = finish(run, capture);
                assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
                assert!(matches!(
                    seek(&mut log),
                    RecordedPendingSeek::Stream {
                        release: Some(_),
                        ..
                    }
                ));
            }
        }
    }
}

#[test]
fn command_capture_checkpoint_retires_pending_stream_traces_across_repeated_captures() {
    let mut run = Run::new();
    let (mut body, stream) = streaming_voice(48000, 1).unwrap();
    body.write_interleaved(&pcm(1700, 1));
    let (_tail, release) = streaming_voice(48000, 1).unwrap();
    let mut command = start(41, stream);
    if let AudioCommand::PlayStream {
        release: target,
        start,
        ..
    } = &mut command
    {
        *target = Some(release);
        start.looping = true;
        start.loop_region = Some(100..1500);
    }
    run.audio.try_send(command).unwrap();
    run.render(113);
    let (mut next, stream) = streaming_voice_with_latency(24000, 1, 120).unwrap();
    let (mut tail, release) = streaming_voice(24000, 1).unwrap();
    tail.write_interleaved(&pcm(1300, 1));
    tail.finish();
    run.audio
        .try_send(replacement(stream, Some(release)))
        .unwrap();
    run.render(17);
    for _ in 0..3 {
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(71);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
        assert_eq!(replay(log, &[1, 17, 223]), run.samples);
        drop(capture);
    }
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(73);
    next.write_interleaved(&pcm(2300, 1));
    next.finish();
    run.render(731);
    run.audio
        .try_send(AudioCommand::KeyOffVoice {
            voice_id: VoiceId(41),
        })
        .unwrap();
    run.render(2117);
    finish(run, capture);
}

#[test]
fn command_capture_checkpoint_rejects_incomplete_pending_stream_history() {
    let mut run = Run::new();
    let (mut body, stream) = streaming_voice(48000, 1).unwrap();
    body.write_interleaved(&pcm(1100, 1));
    run.audio.try_send(start(41, stream)).unwrap();
    run.render(17);
    let (_next, stream) = streaming_voice_with_latency(24000, 1, 120).unwrap();
    let (_tail, release) = streaming_voice(24000, 1).unwrap();
    run.audio
        .try_send(replacement(stream, Some(release)))
        .unwrap();
    run.render(7);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(17);
    let log = finish(run, capture);
    for field in 0..5 {
        let mut invalid = log.clone();
        let RecordedPendingSeek::Stream {
            stream,
            release,
            source_snapshot,
            release_snapshot,
            offset_seconds,
            ..
        } = seek(&mut invalid)
        else {
            panic!("pending stream");
        };
        match field {
            0 => stream.claimed_cursor = None,
            1 => source_snapshot.clear(),
            2 => *release_snapshot = None,
            3 => release.as_mut().unwrap().id = stream.id,
            4 => *offset_seconds = f64::NAN,
            _ => unreachable!(),
        }
        assert!(
            AudioCommandReplay::new(invalid, &acacia_audio_core::AudioMemory::default()).is_err(),
            "field {field}"
        );
    }
}

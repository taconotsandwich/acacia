use acacia_audio::engine::RawId as _;
use acacia_audio_mixer::mixer::state::MixerEngine;
use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_audio::{
    AudioBusId, AudioCommand, AudioFade, AudioMixerSettings, AudioVoiceId, RenderLimits, STREAMING_VOICE_LATENCY_MS,
    VoiceStart,
};

use super::{AudioDecodeStream, WorkerEvent, supported_stream_channels};
use crate::decode::InterruptFlag;
use crate::decode::opus::{MAX_FRAME_SAMPLES, OUTPUT_SAMPLE_RATE, OpusStreamDecoder, pcm_working_set_bytes};
use crate::{VideoClip, VideoError};

const WEBM: &[u8] = include_bytes!("../../decode/fixtures/contracts/tiny_av1_opus.webm");
const BLOCK_FRAMES: usize = 256;

fn clip() -> Arc<VideoClip> {
    Arc::new(VideoClip::from_bytes_internal(WEBM).expect("fixture loads"))
}

fn ten_minute_clip() -> Arc<VideoClip> {
    const DURATION_OFFSET: usize = 256;

    let mut bytes = WEBM.to_vec();
    bytes[DURATION_OFFSET..DURATION_OFFSET + std::mem::size_of::<f64>()].copy_from_slice(&600_000_f64.to_be_bytes());
    let clip = Arc::new(VideoClip::from_bytes_internal(&bytes).expect("long fixture loads"));
    assert!((clip.duration - 600.0).abs() < 1e-6);
    clip
}

fn open_stream(clip: &Arc<VideoClip>, start: f64) -> AudioDecodeStream {
    let mut stream = AudioDecodeStream::for_clip(Arc::clone(clip), start, false).expect("audio stream opens");
    stream.wait_until_primed().expect("audio stream primes");
    stream
}

fn play(stream: &mut AudioDecodeStream, voice_id: AudioVoiceId) -> MixerEngine {
    let consumer = stream.take_consumer().expect("a primed stream has one consumer");
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    mixer
        .prepare_render(RenderLimits::new(MAX_FRAME_SAMPLES, 1), OUTPUT_SAMPLE_RATE)
        .unwrap();
    mixer
        .apply_command(AudioCommand::PlayStream {
            voice_id,
            stream: consumer,
            release: None,
            start: VoiceStart {
                effects: Default::default(),
                sends: Default::default(),
                spatializer: None,
                monitor: None,
                bus: AudioBusId::MASTER,
                priority: 128,
                start_at: None,
                start_frame: 0,
                looping: false,
                loop_region: None,
                fade_in: AudioFade::IMMEDIATE,
                volume: 1.0,
                playback_rate: 1.0,
                pan: 0.0,
                spatial: None,
                ..Default::default()
            },
        })
        .unwrap();
    assert!(stream.is_claimed());
    assert!(stream.is_active());
    mixer
}

fn wait_for_buffered_frames(stream: &mut AudioDecodeStream, frames: usize) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while stream.buffered_frames() < frames {
        stream.poll().expect("audio worker stays healthy");
        assert!(
            Instant::now() < deadline,
            "audio worker buffered {} of {frames} requested frames",
            stream.buffered_frames()
        );
        std::thread::yield_now();
    }
}

fn frames_for(seconds: f64) -> usize {
    (seconds * f64::from(OUTPUT_SAMPLE_RATE)).round() as usize
}

#[test]
fn a_cold_stream_primes_then_plays_through_without_underrunning() {
    let clip = clip();
    let total_frames = frames_for(clip.duration);
    let mut stream = open_stream(&clip, 0.0);
    let primed_frames = usize::try_from(u64::from(OUTPUT_SAMPLE_RATE) * u64::from(STREAMING_VOICE_LATENCY_MS) / 1_000)
        .expect("the priming window fits usize");

    assert_eq!(stream.buffered_frames(), primed_frames);
    assert_eq!(stream.underrun_frames(), 0);

    let mut mixer = play(&mut stream, AudioVoiceId::from_raw(1));
    let mut output = [0.0; BLOCK_FRAMES];
    let mut rendered_frames = 0;
    let mut heard_signal = false;
    while rendered_frames < total_frames {
        let frames = BLOCK_FRAMES.min(total_frames - rendered_frames);
        wait_for_buffered_frames(&mut stream, frames);
        mixer.render(&mut output, frames, 1, OUTPUT_SAMPLE_RATE);
        heard_signal |= output[..frames].iter().any(|sample| sample.abs() > f32::EPSILON);
        rendered_frames += frames;
    }

    assert!(heard_signal, "the decoded soundtrack was silent");
    assert_eq!(stream.underrun_frames(), 0);
}

#[test]
fn seeking_discards_every_queued_pre_seek_sample() {
    const TARGET: f64 = 0.1;
    const COMPARED_FRAMES: usize = 1_024;

    let clip = clip();
    let mut sought = open_stream(&clip, 0.0);
    let old_generation = sought.generation();
    let mut sought_mixer = play(&mut sought, AudioVoiceId::from_raw(2));
    let mut before_seek = [0.0; BLOCK_FRAMES];
    sought_mixer.render(&mut before_seek, BLOCK_FRAMES, 1, OUTPUT_SAMPLE_RATE);
    assert!(
        sought.buffered_frames() > 0,
        "the seek must flush samples that were already queued"
    );

    sought.seek(TARGET).expect("seek request is accepted");
    sought.wait_until_primed().expect("seeked stream primes");
    assert_ne!(sought.generation(), old_generation);

    let mut reference = open_stream(&clip, TARGET);
    let mut reference_mixer = play(&mut reference, AudioVoiceId::from_raw(3));
    let mut sought_output = [0.0; COMPARED_FRAMES];
    let mut reference_output = [0.0; COMPARED_FRAMES];
    sought_mixer.render(&mut sought_output, COMPARED_FRAMES, 1, OUTPUT_SAMPLE_RATE);
    reference_mixer.render(&mut reference_output, COMPARED_FRAMES, 1, OUTPUT_SAMPLE_RATE);

    assert_eq!(sought_output, reference_output);
    assert_eq!(sought.underrun_frames(), 0);
    assert_eq!(reference.underrun_frames(), 0);
}

#[test]
fn end_of_stream_finishes_the_seek_generation_in_its_final_render() {
    const TARGET: f64 = 0.1;
    const TAIL_FRAMES: usize = 64;

    let clip = clip();
    let mut stream = open_stream(&clip, 0.0);
    let old_generation = stream.generation();
    let voice_id = AudioVoiceId::from_raw(4);
    let mut mixer = play(&mut stream, voice_id);

    stream.seek(TARGET).expect("seek request is accepted");
    stream.wait_until_primed().expect("seeked stream primes");
    assert_ne!(stream.generation(), old_generation);
    assert!(stream.ended(), "the remaining clip fits in the primed ring");

    let remaining_frames = frames_for(clip.duration - TARGET);
    assert_eq!(stream.buffered_frames(), remaining_frames);
    let mut output = vec![1.0; remaining_frames + TAIL_FRAMES];
    mixer.render(&mut output, remaining_frames + TAIL_FRAMES, 1, OUTPUT_SAMPLE_RATE);

    assert!(output[remaining_frames..].iter().all(|sample| *sample == 0.0));
    assert!(!mixer.active_voices.contains_key(&voice_id));
    assert_eq!(mixer.drain_reclaims(), 1);
    assert!(!stream.is_active());
    assert!(stream.voice_ended_current_generation());
    assert_eq!(stream.underrun_frames(), 0);

    let consumed_generation = stream.generation();
    stream.seek(TARGET).expect("replay seek is accepted");
    stream.wait_until_primed().expect("replay seek primes");
    assert_ne!(stream.generation(), consumed_generation);
    assert!(stream.ended(), "the replay tail also fits in the ring");
    assert!(
        !stream.voice_ended_current_generation(),
        "the old voice did not consume the replay generation"
    );
}

#[test]
fn seeking_into_the_duration_padding_primes_silence_and_finishes() {
    const TAIL_SECONDS: f64 = 0.01;
    const EXTRA_FRAMES: usize = 32;

    let clip = ten_minute_clip();
    let target = clip.duration - TAIL_SECONDS;
    let remaining_frames = frames_for(TAIL_SECONDS);
    let mut stream = open_stream(&clip, target);

    assert!(stream.ended());
    assert_eq!(stream.buffered_frames(), remaining_frames);

    let voice_id = AudioVoiceId::from_raw(5);
    let mut mixer = play(&mut stream, voice_id);
    let mut output = vec![1.0; remaining_frames + EXTRA_FRAMES];
    mixer.render(&mut output, remaining_frames + EXTRA_FRAMES, 1, OUTPUT_SAMPLE_RATE);

    assert!(output.iter().all(|sample| *sample == 0.0));
    assert!(!mixer.active_voices.contains_key(&voice_id));
    assert!(stream.voice_ended_current_generation());
    assert_eq!(stream.underrun_frames(), 0);
}

#[test]
fn unsupported_channel_metadata_is_rejected_before_ring_allocation() {
    use crate::test_allocation::measure_allocated_bytes;

    let (channels, allocated_bytes) = measure_allocated_bytes(|| supported_stream_channels(u16::MAX));

    assert_eq!(channels, Err(u16::MAX));
    assert_eq!(allocated_bytes, 0);
}

#[test]
fn an_error_from_a_superseded_seek_does_not_fail_the_latest_request() {
    let clip = clip();
    let mut stream = open_stream(&clip, 0.0);
    let superseded = stream.requested_sequence;
    stream.requested_sequence = superseded + 1;

    stream
        .apply_worker_event(WorkerEvent::Error {
            sequence: Some(superseded),
            error: VideoError::Decode("superseded seek failed".into()),
        })
        .expect("a stale seek error is ignored");

    let error = stream
        .apply_worker_event(WorkerEvent::Error {
            sequence: Some(stream.requested_sequence),
            error: VideoError::Decode("current seek failed".into()),
        })
        .expect_err("the current seek error is reported");
    assert!(
        matches!(error, VideoError::Decode(ref message) if message == "current seek failed"),
        "{error:?}"
    );
}

#[test]
fn decoded_pcm_has_a_fixed_three_region_working_set() {
    let mono_region_bytes = MAX_FRAME_SAMPLES * std::mem::size_of::<f32>();
    let clip = clip();
    let decoder = OpusStreamDecoder::open(
        Arc::clone(clip.source_internal()),
        clip.duration,
        Arc::new(InterruptFlag::default()),
    )
    .expect("audio decoder opens")
    .expect("fixture has audio");

    assert_eq!(decoder.packet_buffer_bytes(), mono_region_bytes);
    assert_eq!(pcm_working_set_bytes(1), mono_region_bytes * 3);
    assert_eq!(pcm_working_set_bytes(1), 69_120);
    assert_eq!(pcm_working_set_bytes(2), 138_240);
}

#[test]
fn seeking_into_audible_media_decodes_non_silent_samples() {
    const TARGET: f64 = 0.05;
    const RENDER_FRAMES: usize = 1_024;

    let clip = clip();
    let mut stream = open_stream(&clip, TARGET);
    let mut mixer = play(&mut stream, AudioVoiceId::from_raw(6));
    let mut output = [0.0; RENDER_FRAMES];
    mixer.render(&mut output, RENDER_FRAMES, 1, OUTPUT_SAMPLE_RATE);

    assert!(
        output.iter().any(|sample| sample.abs() > f32::EPSILON),
        "seeking to {TARGET}s produced silence"
    );
}

use super::*;
use acacia_audio_clock::clock::dsp_clock::DspClockInternal;
use acacia_audio_codec::stream::buffers::AudioStreamBufferOptions;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
#[cfg(test)]
use acacia_audio_mixer::mixer::state::render::graph_clip::MixerGraphClip;
use acacia_audio_voice::stream::restart::GraphStreamContext;

#[test]
fn manual_graph_restart_refills_past_the_cached_prefix_without_waiting_for_ticks() {
    let (_, reclaims) = reclaim_channel(4, &acacia_audio_core::AudioMemory::default()).unwrap();
    let clock = Arc::new(acacia_audio_clock::DspClock::new(48_000));
    clock.set_manual_output(true);
    let driver = StreamDriver::new(
        4,
        AudioDiagnostics::default(),
        reclaims,
        clock,
        acacia_audio_core::RenderLimits::new(256, 2),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let context = GraphStreamContext {
        memory: &acacia_audio_core::AudioMemory::default(),
        driver: &driver,
        buffers: AudioStreamBufferOptions {
            ring_ms: 1,
            decode_frames: 128,
            ..Default::default()
        },
    };
    let (streamed, samples) = clip(4096, 44_100);
    let buffered = AudioClip::buffered(samples.into(), 44_100, 1, 4096, 4096.0 / 44_100.0);
    let mut streamed = MixerGraphClip::new(&streamed, 48_000, false, true, Some(context), context.memory).unwrap();
    let mut buffered = MixerGraphClip::new(
        &buffered,
        48_000,
        false,
        true,
        None,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    for _ in 0..3 {
        streamed.restart();
        buffered.restart();
        let mut finished = false;
        for frame in 0..10_000 {
            let mut actual = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
            let (ended, missing) = streamed.sample(frame, 1.3, &mut actual);
            let mut expected = [0.0; acacia_audio_core::MAX_AUDIO_CHANNELS];
            let (expected_end, _) = buffered.sample(frame, 1.3, &mut expected);
            assert_eq!(missing, 0, "frame {frame}");
            assert!(
                (actual[0] - expected[0]).abs() < 1e-6,
                "frame {frame}: {actual:?} vs {expected:?}"
            );
            assert_eq!(ended, expected_end);
            if ended {
                finished = true;
                break;
            }
        }
        assert!(finished);
    }
    driver.shutdown();
}

use acacia_audio_voice::stream::worker::StreamDriver;
use std::sync::Arc;

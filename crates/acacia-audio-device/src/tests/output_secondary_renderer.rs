use super::*;
use crate::{AudioMixer, AudioState};
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, AudioVoiceId, RenderLimits};
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{AudioCommand, AudioMixerSettings, VoiceStart};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_audio_pcm::AudioPcmOptions;
use acacia_audio_voice::voice::source::VoiceSource;

const BLOCK: usize = 100;

#[test]
fn a_stereo_device_keeps_the_frames_it_got_and_counts_the_rest_as_underrun() {
    let config = AudioMixerSettings::default()
        .with_sample_rate(1000)
        .with_buffer_size(BLOCK as u32);
    let (sender, receiver) = crossbeam_channel::bounded(4);
    let audio = AudioState::new(sender, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let subscription = mixer
        .subscribe_pcm(
            AudioBusId::MASTER,
            AudioPcmOptions::default().with_capacity_frames(2048),
        )
        .unwrap();
    let mut engine = MixerEngine::new_from_config(&config);
    engine.prepare_render(RenderLimits::new(BLOCK, 2), 1000).unwrap();
    engine.apply_command(receiver.try_recv().unwrap()).unwrap();
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: Arc::from([1.0; 2 * 2000]),
            clip_sample_rate: 1000,
            clip_channels: 2,
            start: VoiceStart::default(),
        })
        .unwrap();
    let mut block = [0.0; 2 * BLOCK];
    for _ in 0..11 {
        engine.render(&mut block, BLOCK, 2, 1000);
        engine.advance_clock(BLOCK as u64);
    }
    let format = subscription.format();
    assert_eq!(format.channels, 2);
    let shared = Arc::new(SecondaryShared::new(0.0));
    let mut renderer = SecondaryRenderer::new(subscription, Arc::clone(&shared), format);

    let mut output = vec![1.0; 2 * 1200];
    assert_eq!(renderer.render(&mut output), 100);

    assert!(
        output[..2 * 1100]
            .iter()
            .all(|sample| *sample == std::f32::consts::FRAC_1_SQRT_2)
    );
    assert!(output[2 * 1100..].iter().all(|sample| *sample == 0.0));
    assert_eq!(shared.written(), 1100);
    assert_eq!(shared.underruns(), 100);
}

use acacia_audio_core::clip::AudioClip;
use acacia_audio_device::AudioState;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_pcm::managed::ManagedSubscriptions;
use std::sync::Arc;

#[test]
fn managed_voice_subscriptions_share_the_reader_abi() {
    use crate::ffi_types::FfiAudioPcmRead;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let config = AudioConfig {
        sample_rate: 1000,
        buffer_size: 4,
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(32);
    let mut audio = AudioState::new(sender, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    engine.clock = audio.clock_handle();
    let voice = audio
        .play(
            &AudioClip::buffered(Arc::from(vec![1.0; 4]), 1000, 1, 4, 4.0 / 1000.0),
            &PlayOptions::default(),
        )
        .unwrap();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(audio);
    world.insert_resource(ManagedSubscriptions::default());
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
            crate::device::pcm::acacia_audio_voice_subscribe_pcm(voice.0, 8, Out::from(&mut id)),
            StatusCode::Ok
        );
        while let Ok(command) = receiver.try_recv() {
            engine.apply_command(command).unwrap();
        }
        engine.render(&mut out, 4, 2, 1000);
        assert_eq!(
            // SAFETY: `out` is writable for the 8 floats passed with it.
            unsafe {
                crate::device::pcm::acacia_audio_pcm_read(
                    id,
                    out.as_mut_ptr(),
                    8,
                    Out::from(&mut info),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(
            crate::device::pcm::acacia_audio_pcm_release(id),
            StatusCode::Ok
        );
    })
    .expect("no world is bound");
    assert_eq!(info.frames, 4);
    assert!(out.iter().all(|sample| *sample > 0.0));
}

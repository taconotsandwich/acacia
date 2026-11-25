use super::*;
use acacia_audio_device::AudioState;
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig};
use acacia_audio_pcm::AudioPcmRead;
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::enter_world;

fn world() -> (World, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let audio = AudioState::new(sender, &config);
    let mut world = World::new();
    world.insert_resource(AudioMixer::new(audio.mixer_parts(), &config).unwrap());
    world.insert_resource(ManagedSubscriptions::default());
    (world, receiver)
}

#[test]
fn native_reads_preserve_pcm_timestamps_and_stop_drains() {
    let (mut world, receiver) = world();
    enter_world(&mut world, |_| {
        let mut id = 0;
        assert_eq!(
            acacia_audio_mixer_subscribe_pcm(0, 4, Out::from(&mut id)),
            StatusCode::Ok
        );
        let AudioCommand::SetBusAnalyzer {
            analyzer: Some(mut tap),
            ..
        } = receiver.try_recv().unwrap()
        else {
            panic!("missing tap")
        };
        let mut format = FfiAudioPcmFormat {
            sample_rate: 0,
            channels: 0,
        };
        assert_eq!(
            acacia_audio_pcm_get_format(id, Out::from(&mut format)),
            StatusCode::Ok
        );
        assert_eq!((format.sample_rate, format.channels), (48_000, 2));
        tap.analyze(&[0.25; 12], 2, 48_000, 1000);
        let mut status = FfiAudioPcmStatus {
            available_frames: 0,
            dropped_frames: 0,
            finished: 0,
        };
        assert_eq!(
            acacia_audio_pcm_get_status(id, Out::from(&mut status)),
            StatusCode::Ok
        );
        assert_eq!(
            (
                status.available_frames,
                status.dropped_frames,
                status.finished
            ),
            (4, 2, 0)
        );
        assert_eq!(acacia_audio_pcm_stop(id), StatusCode::Ok);
        tap.analyze(&[1.0; 8], 2, 48_000, 1006);
        let mut samples = [0.0; 8];
        let mut read = encode_read(AudioPcmRead::default());
        assert_eq!(
            // SAFETY: `samples` is writable for the 8 floats passed with it.
            unsafe { acacia_audio_pcm_read(id, samples.as_mut_ptr(), 8, Out::from(&mut read)) },
            StatusCode::Ok
        );
        assert_eq!(samples, [0.25; 8]);
        assert_eq!(
            (read.frames, read.dsp_sample, read.timestamp_source),
            (4, 1000, 3)
        );
        assert_eq!(
            acacia_audio_pcm_get_status(id, Out::from(&mut status)),
            StatusCode::Ok
        );
        assert_eq!((status.available_frames, status.finished), (0, 1));
        assert_eq!(acacia_audio_pcm_release(id), StatusCode::Ok);
        assert_eq!(acacia_audio_pcm_release(id), StatusCode::InvalidArgument);
        let mut next = 0;
        assert_eq!(
            acacia_audio_mixer_subscribe_pcm(0, 4, Out::from(&mut next)),
            StatusCode::Ok
        );
        assert_ne!(next, id);
        assert_eq!(acacia_audio_pcm_stop(id), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn bad_pointers_and_sizes_do_not_consume_pcm_or_write_outputs() {
    let (mut world, receiver) = world();
    enter_world(&mut world, |_| {
        let mut id = 99;
        assert_eq!(
            acacia_audio_mixer_subscribe_pcm(0, 4, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_mixer_subscribe_pcm(0, 0, Out::from(&mut id)),
            StatusCode::InvalidArgument
        );
        assert_eq!(id, 99);
        assert!(receiver.is_empty());
        assert_eq!(
            acacia_audio_mixer_subscribe_pcm(0, 4, Out::from(&mut id)),
            StatusCode::Ok
        );
        let AudioCommand::SetBusAnalyzer {
            analyzer: Some(mut tap),
            ..
        } = receiver.try_recv().unwrap()
        else {
            panic!("missing tap")
        };
        tap.analyze(&[0.5; 8], 2, 48_000, 20);
        let mut read = encode_read(AudioPcmRead {
            frames: 99,
            ..Default::default()
        });
        let sentinel = read;
        let mut samples = [-1.0; 8];
        for len in [-1, 3] {
            assert_eq!(
                // SAFETY: `samples` is writable for 8 floats; the export
                // refuses a negative length before writing anything.
                unsafe {
                    acacia_audio_pcm_read(id, samples.as_mut_ptr(), len, Out::from(&mut read))
                },
                StatusCode::InvalidArgument
            );
            assert_eq!(read, sentinel);
            assert_eq!(samples, [-1.0; 8]);
        }
        assert_eq!(
            // SAFETY: `samples` is writable for the 8 floats passed with it.
            unsafe { acacia_audio_pcm_read(id, samples.as_mut_ptr(), 8, Out::null()) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            // SAFETY: the export refuses a null buffer with nonzero length
            // before writing it.
            unsafe { acacia_audio_pcm_read(id, std::ptr::null_mut(), 8, Out::from(&mut read)) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            // SAFETY: `samples` is writable for the 8 floats passed with it.
            unsafe { acacia_audio_pcm_read(0, samples.as_mut_ptr(), 8, Out::from(&mut read)) },
            StatusCode::InvalidArgument
        );
        assert_eq!(read, sentinel);
        assert_eq!(
            // SAFETY: a null buffer with length 0 is never written.
            unsafe { acacia_audio_pcm_read(id, std::ptr::null_mut(), 0, Out::from(&mut read)) },
            StatusCode::Ok
        );
        assert_eq!(read.frames, 0);
        assert_eq!(
            // SAFETY: `samples` is writable for the 8 floats passed with it.
            unsafe { acacia_audio_pcm_read(id, samples.as_mut_ptr(), 8, Out::from(&mut read)) },
            StatusCode::Ok
        );
        assert_eq!(read.frames, 4);
        assert_eq!(samples, [0.5; 8]);
    })
    .expect("no world is bound");
}

#[test]
fn absent_world_and_registry_fail_without_creating_unowned_taps() {
    let mut id = 91;
    assert_eq!(
        acacia_audio_mixer_subscribe_pcm(0, 4, Out::from(&mut id)),
        StatusCode::InternalError
    );
    assert_eq!(id, 91);
    assert_eq!(acacia_audio_pcm_stop(1), StatusCode::InternalError);
    assert_eq!(acacia_audio_pcm_release(1), StatusCode::InternalError);
    let (mut world, receiver) = world();
    world.remove_resource::<ManagedSubscriptions>();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_mixer_subscribe_pcm(0, 4, Out::from(&mut id)),
            StatusCode::InternalError
        );
    })
    .expect("no world is bound");
    assert!(receiver.is_empty());
    assert_eq!(id, 91);
}

use acacia_audio::{
    AudioClip, AudioClipData, AudioCommand, Waveform, ffi::acacia_audio_clip_generated,
};
use acacia_scripting_core::{
    StatusCode,
    abi::Out,
    assets::{loaded_asset, release_asset_handle, typed_asset_handle},
    ffi::world_ptr::enter_world,
};

#[test]
fn generated_clips_use_owned_asset_handles_and_remain_playable_after_release() {
    let (mut world, rx) = super::support::audio_world();
    for (kind, waveform) in [
        Waveform::Sine,
        Waveform::Square,
        Waveform::Sawtooth,
        Waveform::Triangle,
        Waveform::Noise,
    ]
    .into_iter()
    .enumerate()
    {
        let (mut id, mut handle) = ([0; 16], 0);
        assert_eq!(
            acacia_audio_clip_generated(
                kind as u8,
                440.0,
                0.001,
                48_000,
                Out::from(&mut id),
                Out::from(&mut handle),
            ),
            StatusCode::Ok
        );
        let clip = loaded_asset::<AudioClip>(handle).unwrap();
        assert_ne!(id, [0; 16]);
        assert_eq!(
            typed_asset_handle::<AudioClip>(handle)
                .unwrap()
                .id()
                .uuid()
                .as_bytes(),
            &id
        );
        assert_eq!(
            (clip.frames, clip.channels, clip.sample_rate),
            (48, 1, 48_000)
        );
        assert_eq!(clip.duration, 0.001);
        let expected = AudioClip::generated(waveform, 440.0, 0.001, 48_000);
        let (AudioClipData::Buffer(actual), AudioClipData::Buffer(expected)) =
            (&clip.data, &expected.data)
        else {
            panic!("generated clips must contain PCM");
        };
        assert_eq!(actual, expected);

        enter_world(&mut world, |_| {
            assert!(super::support::play(handle, None).is_ok());
        })
        .expect("no world is bound");
        let expected = actual.clone();
        drop(clip);
        release_asset_handle(handle).unwrap();
        assert!(loaded_asset::<AudioClip>(handle).is_none());
        assert!(release_asset_handle(handle).is_err());
        match rx.try_recv().unwrap() {
            AudioCommand::PlayVoice { clip_data, .. } => assert_eq!(clip_data, expected),
            other => panic!("expected generated PCM playback, got {other:?}"),
        }
    }
}

#[test]
fn generation_rejects_invalid_inputs_before_changing_outputs() {
    for (waveform, hz, seconds, rate) in [
        (5, 440.0, 1.0, 48_000),
        (0, f64::NAN, 1.0, 48_000),
        (0, -1.0, 1.0, 48_000),
        (0, 440.0, f64::INFINITY, 48_000),
        (0, 440.0, -1.0, 48_000),
        (0, 440.0, 1.0, 0),
        (0, 440.0, 1.0, u32::MAX),
        (0, 440.0, f64::MAX, 48_000),
        (0, f64::MAX, 1.0, 48_000),
    ] {
        let (mut id, mut handle) = ([123; 16], 456);
        assert_eq!(
            acacia_audio_clip_generated(
                waveform,
                hz,
                seconds,
                rate,
                Out::from(&mut id),
                Out::from(&mut handle),
            ),
            StatusCode::InvalidArgument
        );
        assert_eq!(id, [123; 16]);
        assert_eq!(handle, 456);
    }
    let (mut id, mut handle) = ([123; 16], 456);
    assert_eq!(
        acacia_audio_clip_generated(0, 440.0, 1.0, 48_000, Out::null(), Out::from(&mut handle)),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_audio_clip_generated(0, 440.0, 1.0, 48_000, Out::from(&mut id), Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(id, [123; 16]);
    assert_eq!(handle, 456);
}

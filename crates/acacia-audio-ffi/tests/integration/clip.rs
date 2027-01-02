use acacia_audio::{AudioClip, AudioClipData, AudioCommand, AudioWaveform, RuntimeAudioClip};
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_ffi::acacia_audio_clip_generated;
use acacia_audio_ffi::conversions::{FromFfi, IntoFfi};
use acacia_ffi_abi::Out;
use acacia_scripting_core::{
    StatusCode,
    assets::{loaded_asset, release_asset_handle, typed_asset_handle},
    ffi::world_ptr::enter_world,
};

/// Copy cue `index`'s text of `kind` into `out`, or query its length when
/// `out` is `None`.
fn cue_text(handle: u64, kind: u8, out: Option<&mut [u8]>, capacity: i32) -> i32 {
    let out = out.map_or(std::ptr::null_mut(), <[u8]>::as_mut_ptr);
    // SAFETY: `out` is null or a live buffer of at least `capacity` bytes.
    unsafe { acacia_audio_ffi::acacia_audio_clip_get_cue_text(handle, 0, kind, out, capacity) }
}

#[test]
fn clip_layout_assignments_share_pcm_and_outlive_the_original_handle() {
    use acacia_audio::AudioSpeakerLayout;
    use acacia_audio_ffi::{acacia_audio_clip_get_speaker_layout, acacia_audio_clip_with_speaker_layout};
    use acacia_loader::handle::{Handle, UntypedHandle};
    use acacia_scripting_core::assets::alloc_asset_handle;
    let clip = AudioClip::buffered(vec![0.25; 96].into(), 48_000, 6, 16, 16.0 / 48_000.0);
    let typed = Handle::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&typed);
    assert!(acacia_loader::engine::handle_set_loaded(&typed, clip));
    let original = alloc_asset_handle(UntypedHandle::from_typed(&typed));
    let layout = IntoFfi::into_ffi(&AudioSpeakerLayout::surround_5_1());
    let mut output = IntoFfi::into_ffi(&AudioSpeakerLayout::stereo());
    assert_eq!(
        acacia_audio_clip_get_speaker_layout(original, Out::from(&mut output)),
        StatusCode::Ok
    );
    assert_eq!((output.channels, output.speaker_count), (6, 0));
    let mut id = [99; 16];
    let mut assigned = 123;
    let invalid = IntoFfi::into_ffi(&AudioSpeakerLayout::stereo());
    assert_eq!(
        acacia_audio_clip_with_speaker_layout(original, Some(&invalid), Out::from(&mut id), Out::from(&mut assigned),),
        StatusCode::InvalidArgument
    );
    assert_eq!(assigned, 123);
    assert_eq!(id, [99; 16]);
    assert_eq!(
        acacia_audio_clip_with_speaker_layout(original, Some(&layout), Out::null(), Out::from(&mut assigned),),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_audio_clip_with_speaker_layout(original, None, Out::from(&mut id), Out::from(&mut assigned),),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_audio_clip_with_speaker_layout(original, Some(&layout), Out::from(&mut id), Out::from(&mut assigned),),
        StatusCode::Ok
    );
    let first = loaded_asset::<AudioClip>(original).unwrap();
    let second = loaded_asset::<AudioClip>(assigned).unwrap();
    assert!(
        acacia_audio_core::engine::clip_metadata(&first)
            .speaker_layout
            .is_none()
    );
    assert_eq!(second.speaker_layout().unwrap(), AudioSpeakerLayout::surround_5_1());
    let (AudioClipData::Buffer(first), AudioClipData::Buffer(second)) = (
        acacia_audio::engine::clip_data(&first),
        acacia_audio::engine::clip_data(&second),
    ) else {
        panic!("buffered clips")
    };
    assert!(std::sync::Arc::ptr_eq(first, second));
    release_asset_handle(original).unwrap();
    assert_eq!(
        acacia_audio_clip_get_speaker_layout(assigned, Out::from(&mut output)),
        StatusCode::Ok
    );
    assert_eq!(
        AudioSpeakerLayout::from_ffi(output).unwrap(),
        AudioSpeakerLayout::surround_5_1()
    );
    assert_eq!(
        acacia_audio_clip_get_speaker_layout(original, Out::from(&mut output)),
        StatusCode::InvalidArgument
    );
    assert_eq!((output.channels, output.speaker_count), (6, 6));
    release_asset_handle(assigned).unwrap();
    assert_eq!(
        acacia_audio_clip_get_speaker_layout(assigned, Out::from(&mut output)),
        StatusCode::InvalidArgument
    );
}

#[test]
fn clip_metadata_roundtrips_and_rejects_invalid_reads_without_overwriting_outputs() {
    use acacia_audio::{AudioClipMetadata, AudioCue, AudioSampleLoop};
    use acacia_audio_ffi::ffi_types::{FfiAudioCue, FfiAudioSampleLoop};
    use acacia_audio_ffi::*;
    use acacia_loader::handle::{Handle, UntypedHandle};
    use acacia_scripting_core::assets::alloc_asset_handle;

    use super::support::kept;
    let mut clip = AudioClip::from(RuntimeAudioClip::generated(AudioWaveform::Sine, 440.0, 1.0, 48000).unwrap());
    *acacia_audio_core::engine::clip_metadata_mut(&mut clip) = std::sync::Arc::new(AudioClipMetadata {
        ambisonic_format: None,
        speaker_layout: None,
        cues: vec![
            AudioCue::default()
                .with_id(17)
                .with_frame(123)
                .with_label("入口")
                .with_note("Sing"),
        ],
        loops: vec![
            AudioSampleLoop::default()
                .with_id(17)
                .with_kind(1)
                .with_start(123)
                .with_end(456)
                .with_fraction(99)
                .with_play_count(3),
        ],
    });
    let handle = Handle::<AudioClip>::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, clip));
    let handle = alloc_asset_handle(UntypedHandle::from_typed(&handle));
    assert_eq!(acacia_audio_clip_get_cue_count(handle), 1);
    assert_eq!(acacia_audio_clip_get_loop_count(handle), 1);
    let blank_cue = FfiAudioCue {
        frame: 0,
        id: 0,
        reserved: 7,
    };
    let (status, cue) = kept(blank_cue, |out| acacia_audio_clip_get_cue(handle, 0, out));
    assert_eq!(status, StatusCode::Ok);
    assert_eq!((cue.id, cue.frame, cue.reserved), (17, 123, 0));
    assert_eq!(
        kept(cue, |out| acacia_audio_clip_get_cue(handle, 1, out)),
        (StatusCode::InvalidArgument, cue)
    );
    assert_eq!(
        acacia_audio_clip_get_cue(handle, 0, Out::null()),
        StatusCode::InvalidArgument
    );
    let blank_loop = FfiAudioSampleLoop {
        start: 0,
        end: 0,
        id: 0,
        kind: 0,
        fraction: 0,
        play_count: 0,
    };
    let (status, sample_loop) = kept(blank_loop, |out| acacia_audio_clip_get_loop(handle, 0, out));
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        (
            sample_loop.start,
            sample_loop.end,
            sample_loop.fraction,
            sample_loop.play_count
        ),
        (123, 456, 99, 3)
    );
    let mut text = [99u8; 6];
    assert_eq!(cue_text(handle, 0, None, 0), 6);
    assert_eq!(cue_text(handle, 0, Some(&mut text), 5), 6);
    assert_eq!(text, [99; 6]);
    assert_eq!(cue_text(handle, 0, Some(&mut text), 6), 6);
    assert_eq!(&text, "入口".as_bytes());
    assert_eq!(cue_text(handle, 1, Some(&mut text), 6), 4);
    assert_eq!(&text[..4], b"Sing");
    assert_eq!(cue_text(handle, 2, None, 0), -1);
    release_asset_handle(handle).unwrap();
    assert_eq!(acacia_audio_clip_get_cue_count(handle), -1);
    assert_eq!(acacia_audio_clip_get_loop_count(handle), -1);
    assert_eq!(
        kept(sample_loop, |out| acacia_audio_clip_get_loop(handle, 0, out)),
        (StatusCode::InvalidArgument, sample_loop)
    );
}

#[test]
fn generated_clips_use_owned_asset_handles_and_remain_playable_after_release() {
    let (mut world, rx) = super::support::audio_world();
    for (kind, waveform) in [
        AudioWaveform::Sine,
        AudioWaveform::Square,
        AudioWaveform::Sawtooth,
        AudioWaveform::Triangle,
        AudioWaveform::Noise,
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
            typed_asset_handle::<AudioClip>(handle).unwrap().id().value().as_bytes(),
            &id
        );
        assert_eq!((clip.frames, clip.channels, clip.sample_rate), (48, 1, 48_000));
        assert_eq!(clip.duration, 0.001);
        let expected = RuntimeAudioClip::generated(waveform, 440.0, 0.001, 48_000).unwrap();
        let (AudioClipData::Buffer(actual), AudioClipData::Buffer(expected)) = (
            acacia_audio::engine::clip_data(&clip),
            acacia_audio::engine::clip_data(&expected),
        ) else {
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
            acacia_audio_clip_generated(waveform, hz, seconds, rate, Out::from(&mut id), Out::from(&mut handle),),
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

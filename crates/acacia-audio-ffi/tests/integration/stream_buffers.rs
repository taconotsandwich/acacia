use acacia_audio_ffi::ffi_types::{FfiAudioStreamBufferOptions, FfiAudioStreamBufferStatus};
use acacia_audio_ffi::*;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::support::kept;

const BLANK: FfiAudioStreamBufferOptions = FfiAudioStreamBufferOptions {
    ring_ms: 0,
    decode_frames: 0,
    read_chunk_bytes: 0,
    refill_percent: 0,
    prebuffer_percent: 0,
};

fn read() -> (StatusCode, (u32, u32, u32, u32)) {
    let (status, value) = read_options();
    (
        status,
        (
            value.ring_ms,
            value.decode_frames,
            value.refill_percent,
            value.prebuffer_percent,
        ),
    )
}

fn read_options() -> (StatusCode, FfiAudioStreamBufferOptions) {
    kept(BLANK, |out| acacia_audio_get_stream_buffers(out))
}

fn read_status() -> (StatusCode, FfiAudioStreamBufferStatus) {
    let blank = FfiAudioStreamBufferStatus {
        active_decoders: 0,
        pending_decoders: 0,
        buffered_frames: 0,
        capacity_frames: 0,
        requested_capacity_frames: 0,
        refill_count: 0,
        decoded_frames: 0,
    };
    kept(blank, |out| acacia_audio_get_stream_buffer_status(out))
}

#[test]
fn stream_buffer_configuration_roundtrips_and_rejects_invalid_policies_atomically() {
    let (mut world, rx) = super::support::voice_world();
    enter_world(&mut world, |_| {
        let (status, (ring_ms, decode_frames, ..)) = read();
        assert_eq!((status, ring_ms, decode_frames), (StatusCode::Ok, 1500, 1024));
        for (ring_ms, decode_frames, refill_percent, prebuffer_percent) in
            [(1, 128, 1, 0), (10_000, 16_384, 100, 100), (25, 2048, 73, 51)]
        {
            let options = FfiAudioStreamBufferOptions {
                ring_ms,
                decode_frames,
                read_chunk_bytes: 512,
                refill_percent,
                prebuffer_percent,
            };
            assert_eq!(acacia_audio_set_stream_buffers(Some(&options)), StatusCode::Ok);
            assert_eq!(
                read(),
                (
                    StatusCode::Ok,
                    (ring_ms, decode_frames, refill_percent, prebuffer_percent)
                )
            );
        }
        let (_, value) = read_options();
        for read_chunk_bytes in [0, 255, 1_048_577, u32::MAX] {
            let invalid = FfiAudioStreamBufferOptions {
                read_chunk_bytes,
                ..value
            };
            assert_eq!(
                acacia_audio_set_stream_buffers(Some(&invalid)),
                StatusCode::InvalidArgument
            );
        }
        for (refill_percent, prebuffer_percent) in [(0, 0), (101, 25), (50, 51), (100, 101)] {
            let invalid = FfiAudioStreamBufferOptions {
                refill_percent,
                prebuffer_percent,
                ..value
            };
            assert_eq!(
                acacia_audio_set_stream_buffers(Some(&invalid)),
                StatusCode::InvalidArgument
            );
        }
        for (ring_ms, decode_frames) in [(0, 128), (10_001, 128), (25, 0), (25, 127), (25, 16_385)] {
            assert_eq!(
                acacia_audio_set_stream_buffers(Some(&FfiAudioStreamBufferOptions {
                    ring_ms,
                    decode_frames,
                    read_chunk_bytes: 512,
                    refill_percent: 50,
                    prebuffer_percent: 25,
                })),
                StatusCode::InvalidArgument
            );
        }
        assert_eq!(acacia_audio_set_stream_buffers(None), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_audio_get_stream_buffers(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(read(), (StatusCode::Ok, (25, 2048, 73, 51)));
        assert_eq!(read_options().1.read_chunk_bytes, 512);
        let (status, value) = read_status();
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            (value.active_decoders, value.pending_decoders, value.capacity_frames),
            (0, 0, 0)
        );
        assert_eq!(
            acacia_audio_get_stream_buffer_status(Out::null()),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    assert!(rx.is_empty());
    assert_eq!(read_status().0, StatusCode::InternalError);
    assert_eq!(read().0, StatusCode::InternalError);
}

#[cfg(feature = "wav")]
#[test]
fn changed_policy_resizes_live_streams_and_applies_to_future_opens_and_seeks() {
    use acacia_audio::{
        Audio, AudioCodec, AudioCommand, AudioPlayOptions, AudioStreamBufferOptions, engine::AudioState,
    };
    let (mut world, rx) = super::support::voice_world();
    let clip = acacia_audio_core::engine::streaming_encoded_clip(
        "buffers.wav".into(),
        AudioCodec::Wav,
        super::support::generate_pcm16_wav_bytes(48_000, 1, 4096).into(),
        48_000,
        1,
        4096,
        4096.0 / 48_000.0,
    );
    let mut audio = world.resource_mut::<Audio>();
    let audio = AudioState::of_mut(&mut audio);
    audio
        .set_stream_buffers(
            AudioStreamBufferOptions::default()
                .with_ring_ms(10)
                .with_decode_frames(128),
        )
        .unwrap();
    let voice = audio.play(&clip, &AudioPlayOptions::default()).unwrap();
    let AudioCommand::PlayStream { stream: original, .. } = rx.recv().unwrap() else {
        panic!("missing stream")
    };
    assert_eq!(original.monitor().capacity_frames(), 480);
    audio
        .set_stream_buffers(
            AudioStreamBufferOptions::default()
                .with_ring_ms(20)
                .with_decode_frames(4096),
        )
        .unwrap();
    audio.play(&clip, &AudioPlayOptions::default()).unwrap();
    let AudioCommand::PlayStream { stream: next, .. } = rx.recv().unwrap() else {
        panic!("missing stream")
    };
    assert_eq!(next.monitor().capacity_frames(), 960);
    audio.seek(voice, 0.01).unwrap();
    let AudioCommand::ReplaceStream { stream: reopened, .. } = rx.recv().unwrap() else {
        panic!("missing replacement")
    };
    assert_eq!(reopened.monitor().capacity_frames(), 960);
    assert_eq!(original.monitor().capacity_frames(), 960);
}

#[cfg(feature = "wav")]
#[test]
fn a_prefetch_holds_its_block_until_it_is_released() {
    let (mut world, _rx) = super::support::voice_world();
    let clip = acacia_loader::Handle::<acacia_audio::AudioClip>::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&clip);
    assert!(acacia_loader::engine::handle_set_loaded(
        &clip,
        acacia_audio_core::engine::streaming_encoded_clip(
            "prefetch.wav".into(),
            acacia_audio::AudioCodec::Wav,
            super::support::generate_pcm16_wav_bytes(48_000, 1, 48_000).into(),
            48_000,
            1,
            48_000,
            1.0,
        )
    ));
    let streamed =
        acacia_scripting_core::assets::alloc_asset_handle(acacia_loader::handle::UntypedHandle::from_typed(&clip));
    enter_world(&mut world, |_| {
        let (status, prefetch) = kept(0, |out| acacia_audio_stream_prefetch_create(streamed, out));
        assert_eq!(status, StatusCode::Ok);
        let (status, frames) = kept(0, |out| acacia_audio_stream_prefetch_get_frames(prefetch, out));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(frames, 18_000);
        assert_eq!(acacia_audio_stream_prefetch_release(prefetch), StatusCode::Ok);
        assert_ne!(acacia_audio_stream_prefetch_release(prefetch), StatusCode::Ok);
        let (status, _) = kept(0, |out| acacia_audio_stream_prefetch_get_frames(prefetch, out));
        assert_ne!(status, StatusCode::Ok);

        let buffered = super::support::make_audio_handle();
        assert_ne!(
            kept(0, |out| acacia_audio_stream_prefetch_create(buffered, out)).0,
            StatusCode::Ok
        );
        assert_ne!(
            kept(0, |out| acacia_audio_stream_prefetch_create(0, out)).0,
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_stream_prefetch_create(streamed, Out::null()),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

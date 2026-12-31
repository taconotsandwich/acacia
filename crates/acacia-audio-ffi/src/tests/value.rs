use super::*;

/// The status and the text of [`sample`]'s error for each byte, in the order
/// of C# `AudioError`.
const SAMPLES: [(StatusCode, &str); 17] = [
    (
        StatusCode::PoolFull,
        "audio memory budget Some(Streams) exceeded: requested 64 bytes, 16 available",
    ),
    (StatusCode::InvalidArgument, "unsupported audio format: tracker module"),
    (StatusCode::InvalidArgument, "decode error: truncated frame"),
    (
        StatusCode::InvalidArgument,
        "seek out of range: requested frame 96, total 48",
    ),
    (StatusCode::InvalidArgument, "I/O error: disk unplugged"),
    (StatusCode::PoolFull, "no voice slot available"),
    (StatusCode::InvalidArgument, "invalid bus: Ambience"),
    (StatusCode::InvalidArgument, "audio clip has invalid format metadata"),
    (
        StatusCode::InvalidArgument,
        "audio clip has 32 channels; the render limit is 18",
    ),
    (
        StatusCode::InvalidArgument,
        "audio clip sample-rate ratio 9.000 exceeds the render limit 8.000",
    ),
    (StatusCode::PoolFull, "audio command queue full"),
    (
        StatusCode::InvalidArgument,
        "invalid audio parameter volume: must be finite",
    ),
    (
        StatusCode::InvalidArgument,
        "invalid audio event: unknown concurrency group",
    ),
    (
        StatusCode::InvalidArgument,
        "source graph node 3 pin 'in': not connected",
    ),
    (StatusCode::InvalidArgument, "audio device error: no output stream"),
    (StatusCode::InvalidArgument, "audio device lost: headphones unplugged"),
    (StatusCode::InvalidArgument, "microphone permission is denied"),
];

#[test]
fn every_variant_crosses_as_its_own_byte_with_its_status_and_text() {
    for (byte, (status, text)) in (0u8..).zip(SAMPLES) {
        let error = sample(byte).expect("every byte below the count has a sample");
        assert_eq!(code(&error), byte, "{error:?}");
        assert_eq!(status_from_audio_error(error), status, "{text}");
        assert_eq!(peek_last_error(), text);
        assert_eq!(acacia_audio_last_error(), byte, "{text}");
    }
    assert!(sample(17).is_none());
    assert!(sample(u8::MAX).is_none());
}

#[test]
fn the_last_error_is_the_variant_of_the_message_in_the_buffer_and_of_no_other() {
    assert_eq!(acacia_audio_last_error(), 255, "nothing failed on this thread");

    status_from_audio_error(AudioError::NoVoiceSlot);
    assert_eq!(acacia_audio_last_error(), 5);
    assert_eq!(acacia_audio_last_error(), 5, "reading does not clear it");

    assert_eq!(invalid("out: null pointer"), StatusCode::InvalidArgument);
    assert_eq!(
        acacia_audio_last_error(),
        255,
        "a failure of another kind replaced the message"
    );

    status_from_audio_error(AudioError::CommandQueueFull);
    assert_eq!(acacia_audio_last_error(), 10);
    set_last_error("");
    assert_eq!(acacia_audio_last_error(), 255, "the message was taken");

    status_from_audio_error(AudioError::InvalidGraph(String::new()));
    assert_eq!(peek_last_error(), "");
    assert_eq!(acacia_audio_last_error(), 255, "an empty buffer names no error");
}

use crate::conversions::IntoFfi;
use crate::device::ambisonics::{
    acacia_audio_ambisonic_conversion_matrix, acacia_audio_ambisonic_decoding_matrix,
    acacia_audio_ambisonic_encoding_matrix, acacia_audio_ambisonic_rotation_matrix,
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;

#[test]
fn ambisonic_ffi_returns_known_conversion_and_decoder_gains() {
    let mut gains = [99.0; 16];
    // SAFETY: `gains` holds the 16 writable floats claimed.
    let status = unsafe { acacia_audio_ambisonic_conversion_matrix(1, 0, gains.as_mut_ptr(), 16) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        gains,
        [
            std::f32::consts::SQRT_2,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
            1.0,
            0.0,
            0.0
        ]
    );
    let layout = IntoFfi::into_ffi(&acacia_audio_core::AudioSpeakerLayout::stereo());
    // SAFETY: `gains` holds 16 writable floats, more than the 8 claimed.
    let status = unsafe { acacia_audio_ambisonic_decoding_matrix(0, Some(&layout), gains.as_mut_ptr(), 8) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(&gains[..8], &[0.5, 0.5, 0.0, 0.0, 0.5, -0.5, 0.0, 0.0]);
}

#[test]
fn ambisonic_ffi_errors_leave_destination_unchanged() {
    let mut gains = [99.0; 16];
    let out = gains.as_mut_ptr();
    // SAFETY: `gains` holds 16 writable floats, at least as many as each call
    // claims, and every call is refused before anything is written.
    let results = unsafe {
        [
            acacia_audio_ambisonic_encoding_matrix(2, 1.0, 0.0, 0.0, out, 4),
            acacia_audio_ambisonic_encoding_matrix(0, 0.0, 0.0, 0.0, out, 4),
            acacia_audio_ambisonic_encoding_matrix(0, 1.0, 0.0, 0.0, out, 3),
            acacia_audio_ambisonic_encoding_matrix(0, 1.0, 0.0, 0.0, std::ptr::null_mut(), 4),
            acacia_audio_ambisonic_conversion_matrix(0, 2, out, 16),
            acacia_audio_ambisonic_rotation_matrix(0, 0.0, 0.0, 0.0, 0.0, out, 16),
            acacia_audio_ambisonic_rotation_matrix(0, 0.0, 0.0, 0.0, f32::NAN, out, 16),
            acacia_audio_ambisonic_decoding_matrix(0, None, out, 8),
        ]
    };
    for result in results {
        assert_eq!(result, StatusCode::InvalidArgument);
    }
    assert_eq!(peek_last_error(), "layout: null pointer");
    assert_eq!(gains, [99.0; 16]);
}

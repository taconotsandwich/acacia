use super::*;
use crate::conversions::IntoFfi;
use crate::ffi_types::{FfiAudioMixMatrix, FfiAudioSpeakerLayout};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;

#[test]
fn layout_conversion_validates_counts_order_and_null_outputs() {
    let mut layout = FfiAudioSpeakerLayout {
        channels: 0,
        speaker_count: 0,
        speakers: [0; 18],
    };
    assert_eq!(
        acacia_audio_layout_from_wave_mask(0x60f, 6, Out::from(&mut layout)),
        StatusCode::Ok
    );
    assert_eq!((layout.channels, layout.speaker_count), (6, 6));
    assert_eq!(&layout.speakers[..6], &[0, 1, 2, 3, 9, 10]);
    let mut mask = 0;
    let mut present = 0;
    assert_eq!(
        acacia_audio_layout_get_wave_mask(
            Some(&layout),
            Out::from(&mut mask),
            Out::from(&mut present)
        ),
        StatusCode::Ok
    );
    assert_eq!((mask, present), (0x60f, 1));
    layout.speakers.swap(0, 1);
    assert_eq!(
        acacia_audio_layout_get_wave_mask(
            Some(&layout),
            Out::from(&mut mask),
            Out::from(&mut present)
        ),
        StatusCode::Ok
    );
    assert_eq!((mask, present), (0, 0));
    assert_eq!(
        acacia_audio_layout_get_wave_mask(Some(&layout), Out::null(), Out::from(&mut present)),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "mask: null pointer");
    layout.speaker_count = 7;
    assert_eq!(
        acacia_audio_layout_validate(Some(&layout)),
        StatusCode::InvalidArgument
    );
    layout.speaker_count = 6;
    layout.speakers[0] = 255;
    assert_eq!(
        acacia_audio_layout_validate(Some(&layout)),
        StatusCode::InvalidArgument
    );
    layout.speakers[0] = layout.speakers[1];
    assert_eq!(
        acacia_audio_layout_validate(Some(&layout)),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_audio_layout_validate(None),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "input: null pointer");
    assert_eq!(
        acacia_audio_layout_from_wave_mask(3, 2, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "output: null pointer");
}

#[test]
fn default_matrix_routes_center_and_surround_without_lfe() {
    let input = IntoFfi::into_ffi(&SpeakerLayout::surround_5_1());
    let output = IntoFfi::into_ffi(&SpeakerLayout::stereo());
    let mut gains = [99.0; 12];
    // SAFETY: `gains` holds 12 writable floats, more than the 11 claimed.
    let status = unsafe {
        acacia_audio_mix_matrix_default(Some(&input), Some(&output), gains.as_mut_ptr(), 11)
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(gains, [99.0; 12]);
    // SAFETY: `gains` holds the 12 writable floats claimed.
    let status = unsafe {
        acacia_audio_mix_matrix_default(Some(&input), Some(&output), gains.as_mut_ptr(), 12)
    };
    assert_eq!(status, StatusCode::Ok);
    let half = std::f32::consts::FRAC_1_SQRT_2;
    assert_eq!(
        gains,
        [
            1.0, 0.0, half, 0.0, half, 0.0, 0.0, 1.0, half, 0.0, 0.0, half
        ]
    );
    // SAFETY: a null `gains` is reported before anything is written.
    let status = unsafe {
        acacia_audio_mix_matrix_default(Some(&input), Some(&output), std::ptr::null_mut(), 12)
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "gains: null pointer with length 12");
}

#[test]
fn matrix_conversion_rejects_aliasing_and_bad_shapes_before_writing() {
    let mut gains = [0.0, -1.0, 2.0, 0.0];
    let gains_ptr = gains.as_mut_ptr();
    let mut matrix = FfiAudioMixMatrix {
        input_channels: 2,
        output_channels: 2,
        gains: gains_ptr.cast_const(),
        gain_count: 4,
    };
    let input = [1.0, 2.0, 3.0, 4.0];
    let mut output = [99.0; 4];
    let output_ptr = output.as_mut_ptr();
    let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        // SAFETY: the gains, `input` and `output` hold the four floats each
        // claims, and `output` is separate storage.
        let status = unsafe {
            acacia_audio_mix_matrix_process(Some(&matrix), input.as_ptr(), 4, output_ptr, 4)
        };
        assert_eq!(status, StatusCode::Ok);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert_eq!(output, [-2.0, 2.0, -4.0, 6.0]);
    for count in [1, 3] {
        // SAFETY: `input` holds at least `count` floats and `output` four.
        let status = unsafe {
            acacia_audio_mix_matrix_process(Some(&matrix), input.as_ptr(), count, output_ptr, 4)
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(output, [-2.0, 2.0, -4.0, 6.0]);
    }
    // SAFETY: the overlap of `output` with the input is refused before either
    // is borrowed mutably.
    let status = unsafe {
        acacia_audio_mix_matrix_process(Some(&matrix), output_ptr.cast_const(), 4, output_ptr, 4)
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(
        peek_last_error(),
        "matrix output overlaps input or gain storage"
    );
    // SAFETY: the overlap of the output with the gains is refused before
    // anything is written.
    let status =
        unsafe { acacia_audio_mix_matrix_process(Some(&matrix), input.as_ptr(), 4, gains_ptr, 4) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(gains, [0.0, -1.0, 2.0, 0.0]);
    matrix.input_channels = 0;
    // SAFETY: as in the first call; the shape is refused before writing.
    let status =
        unsafe { acacia_audio_mix_matrix_process(Some(&matrix), input.as_ptr(), 4, output_ptr, 4) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(output, [-2.0, 2.0, -4.0, 6.0]);
    matrix.input_channels = 2;
    // SAFETY: zero-length buffers are never read or written.
    let status = unsafe {
        acacia_audio_mix_matrix_process(Some(&matrix), std::ptr::null(), 0, std::ptr::null_mut(), 0)
    };
    assert_eq!(status, StatusCode::Ok);
    // SAFETY: a null matrix is reported before any buffer is touched.
    let status = unsafe { acacia_audio_mix_matrix_process(None, input.as_ptr(), 4, output_ptr, 4) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "matrix: null pointer");
}

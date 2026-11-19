//! What a video surface actually puts on screen.
//!
//! Presentation converts YUV in a fragment shader, so the conversion stopped
//! being covered by the decoder's own unit tests the moment it moved off the
//! CPU: the matrix has to survive a uniform in the layout the shader declares,
//! three planes have to land in the right textures at the right strides, and
//! the transfer function has to be applied exactly once. None of that fails to
//! compile when it is wrong, and none of it is visible from either side alone.
//!
//! So this renders surfaces through the real UI pipeline against the baked
//! shader library and reads the pixels back. Flat probes use the decoder's own
//! `to_rgba8`; decoded fixtures use a CPU reference with the production
//! sampler and the matrices the shader claims to apply.
//!
//! `#[ignore]`d like this crate's other GPU tests, so an ordinary package run
//! needs no adapter and the `GpuReadback` tier runs them with `--ignored`.
//!
//! `audio_live` beside them speaks to the live audio service of a real Play
//! session.

#![cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-video"
))]

use acacia_gpu::DeviceClass;
use acacia_gpu::api::TextureFormat;
use acacia_video::decode::compose;
use acacia_video::{
    ColorMatrix, ColorPrimaries, ColorRange, DisplayGeometry, FrameColor, Rotation,
    TransferFunction, VideoError, VideoPresentation,
};

#[cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-audio"
))]
mod audio_live;
mod frames;
mod harness;
mod reference;

use frames::{
    BT601_PRIMARIES, BT709_PRIMARIES, FULL_RANGE, LIMITED_RANGE, NON_SQUARE_PIXELS, TEN_BIT,
    decode_first_frame, flat_frame, open_fixture_decoder, poster, ramp_frame, with_odd_width,
};
use harness::{Presenter, channels_match, native_gpu, shader_library};
use reference::{assert_pixels_match, cpu_reference};

#[derive(Clone, Copy)]
struct FixtureCase {
    name: &'static str,
    bytes: &'static [u8],
    color: FrameColor,
    tolerance: u8,
}

const COLOR_FIXTURES: [FixtureCase; 4] = [
    FixtureCase {
        name: "limited-range-bt709",
        bytes: LIMITED_RANGE,
        color: FrameColor {
            matrix: ColorMatrix::Bt709,
            range: ColorRange::Limited,
            primaries: ColorPrimaries::Bt709,
            transfer: TransferFunction::Srgb,
        },
        // Apple M4 wgpu/Metal measured 1 across both RGBA8 target formats.
        tolerance: 1,
    },
    FixtureCase {
        name: "full-range-bt709",
        bytes: FULL_RANGE,
        color: FrameColor {
            matrix: ColorMatrix::Bt709,
            range: ColorRange::Full,
            primaries: ColorPrimaries::Bt709,
            transfer: TransferFunction::Srgb,
        },
        // Apple M4 wgpu/Metal measured 1 across both RGBA8 target formats.
        tolerance: 1,
    },
    FixtureCase {
        name: "limited-range-bt601",
        bytes: BT601_PRIMARIES,
        color: FrameColor {
            matrix: ColorMatrix::Bt601,
            range: ColorRange::Limited,
            primaries: ColorPrimaries::Bt601,
            transfer: TransferFunction::Srgb,
        },
        // Apple M4 wgpu/Metal measured 1 across both RGBA8 target formats.
        tolerance: 1,
    },
    FixtureCase {
        name: "limited-range-bt709-signalled",
        bytes: BT709_PRIMARIES,
        color: FrameColor {
            matrix: ColorMatrix::Bt709,
            range: ColorRange::Limited,
            primaries: ColorPrimaries::Bt709,
            transfer: TransferFunction::Srgb,
        },
        // Apple M4 wgpu/Metal measured 1 across both RGBA8 target formats.
        tolerance: 1,
    },
];

// Apple M4 wgpu/Metal measured 1 across both RGBA8 target formats.
const NON_SQUARE_TOLERANCE: u8 = 1;
// Apple M4 wgpu/Metal measured 1 across both RGBA8 target formats.
const ODD_WIDTH_TOLERANCE: u8 = 1;
// Software adapters use an allowance of 3 for every decoded case and both
// RGBA8 target formats. The fixture matrix validates it against the pinned
// Mesa/LLVM image; hardware adapters retain each case's tolerance.
const SOFTWARE_TOLERANCE: u8 = 3;

/// Decode the fixture matrix, send the real planes through the production UI
/// uploader and video shader, render the surface, and compare its readback to
/// a CPU implementation of the shader's stated colour policy.
#[test]
#[ignore = "requires a GPU adapter (run with --ignored)"]
fn decoded_fixture_matrix_survives_ui_presentation() {
    assert_ten_bit_fixture_is_refused();
    let Some(gpu) = native_gpu() else {
        return;
    };
    let software = gpu.adapter_info().device_class == DeviceClass::Software;
    let tolerance = |hardware: u8| {
        if software {
            SOFTWARE_TOLERANCE
        } else {
            hardware
        }
    };
    let shaders = shader_library();
    let formats = [TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb];
    let mut measured = [0u8; COLOR_FIXTURES.len() + 2];

    for format in formats {
        let mut presenter = Presenter::new(&gpu, &shaders, format);
        for (index, case) in COLOR_FIXTURES.iter().enumerate() {
            let frame = decode_first_frame(case.bytes);
            assert_eq!(frame.color, case.color, "{} metadata", case.name);
            let expected = cpu_reference(
                &frame,
                (frame.width, frame.height),
                [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            );
            let actual = presenter.present(&gpu, &frame);
            measured[index] = measured[index].max(assert_pixels_match(
                case.name,
                format,
                &actual,
                &expected,
                (frame.width, frame.height),
                tolerance(case.tolerance),
            ));
        }

        let frame = decode_first_frame(NON_SQUARE_PIXELS);
        assert_eq!(frame.geometry.pixel_aspect_ratio, 2.0);
        let coded = [frame.width as f32, frame.height as f32];
        let display = frame.geometry.display_size(coded);
        let fit = VideoPresentation::default().fit_transform(display, [128.0, 128.0]);
        let transform = compose(frame.geometry.sample_transform(coded), fit);
        let dimensions = (128, 128);
        let expected = cpu_reference(&frame, dimensions, [1.0, 0.0, 0.0, 2.0, 0.0, -0.5]);
        let actual = presenter.present_with(&gpu, &frame, dimensions, transform);
        measured[COLOR_FIXTURES.len()] = measured[COLOR_FIXTURES.len()].max(assert_pixels_match(
            "non-square-pixels-2-to-1",
            format,
            &actual,
            &expected,
            dimensions,
            tolerance(NON_SQUARE_TOLERANCE),
        ));

        let frame = with_odd_width(decode_first_frame(LIMITED_RANGE));
        let dimensions = (frame.width, frame.height);
        let expected = cpu_reference(&frame, dimensions, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let actual = presenter.present(&gpu, &frame);
        measured[COLOR_FIXTURES.len() + 1] =
            measured[COLOR_FIXTURES.len() + 1].max(assert_pixels_match(
                "odd-width-63",
                format,
                &actual,
                &expected,
                dimensions,
                tolerance(ODD_WIDTH_TOLERANCE),
            ));
    }

    for (case, maximum) in COLOR_FIXTURES.iter().zip(measured) {
        eprintln!(
            "video presentation tolerance: case={} measured_max={maximum}",
            case.name
        );
    }
    eprintln!(
        "video presentation tolerance: case=non-square-pixels-2-to-1 measured_max={}",
        measured[COLOR_FIXTURES.len()]
    );
    eprintln!(
        "video presentation tolerance: case=odd-width-63 measured_max={}",
        measured[COLOR_FIXTURES.len() + 1]
    );
}

fn assert_ten_bit_fixture_is_refused() {
    let mut decoder = open_fixture_decoder(TEN_BIT);
    let error = match decoder.next_frame() {
        Err(error) => error,
        Ok(frame) => panic!("ten-bit fixture rendered instead of being refused: {frame:?}"),
    };
    match error {
        VideoError::Unsupported(reason) => {
            assert_eq!(reason, "AV1 bit depth 10 is not 8");
            eprintln!("video presentation case=ten-bit outcome=refused reason={reason:?}");
        }
        error => panic!("ten-bit fixture failed without the named refusal: {error}"),
    }
}

/// A flat frame has no chroma edges, so the shader's linear chroma sampling
/// and `to_rgba8`'s nearest-neighbour lookup have to agree exactly. That makes
/// this the case that pins the matrix, the range handling, and the transfer
/// function, with no resampling left to absorb an error.
///
/// Run against both target formats on purpose. One asks the shader to encode
/// and the other asks the hardware to, and the expected bytes are the same
/// either way -- which is what distinguishes a correct pair from a pair whose
/// mistakes cancel on whichever format happened to be under test.
#[test]
#[ignore = "requires a GPU adapter (run with --ignored)"]
fn a_flat_frame_presents_the_colour_the_decoder_would_compute() {
    let Some(gpu) = native_gpu() else {
        return;
    };
    let shaders = shader_library();
    let base = poster();

    // Black, white, mid grey, and the three primaries at their limited-range
    // levels: spread enough that a transposed matrix or a dropped offset moves
    // at least one of them well past the tolerance.
    let probes: [(u8, u8, u8); 6] = [
        (16, 128, 128),
        (235, 128, 128),
        (128, 128, 128),
        (82, 90, 240),
        (145, 54, 34),
        (41, 240, 110),
    ];

    for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb] {
        let mut presenter = Presenter::new(&gpu, &shaders, format);
        for matrix in [ColorMatrix::Bt709, ColorMatrix::Bt601] {
            for range in [ColorRange::Limited, ColorRange::Full] {
                for (luma, cb, cr) in probes {
                    let mut frame = flat_frame(&base, luma, cb, cr);
                    frame.color.matrix = matrix;
                    frame.color.range = range;
                    let expected = frame.to_rgba8().expect("the CPU conversion is the oracle");
                    let actual = presenter.present(&gpu, &frame);
                    assert_eq!(actual.len(), expected.len());
                    for (index, (got, want)) in actual
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(expected.as_chunks::<4>().0)
                        .enumerate()
                    {
                        assert!(
                            channels_match(got, want),
                            "{format:?} {matrix:?} {range:?} yuv=({luma},{cb},{cr}) \
                             pixel {index}: presented {got:?}, decoder says {want:?}",
                        );
                    }
                }
            }
        }
    }
}

/// The same comparison over source colour spaces that are not the output's.
///
/// The flat test above covers the canonical profile, where the gamut matrix is
/// the identity and the source curve is the output curve -- so it pins the YUV
/// matrix and nothing after it. Both would still pass with the gamut matrix
/// dropped from the uniform and the transfer parameters ignored, because on
/// that path neither does anything.
///
/// These do something. BT.2020 primaries rotate every channel and gamma 2.8
/// bends the whole ramp, so a shader that reads the wrong uniform offset, or
/// packs a `mat3x3` without WGSL's column padding, or applies the curve with
/// the parameters in the wrong order, moves these pixels and cannot move the
/// ones above.
#[test]
#[ignore = "requires a GPU adapter (run with --ignored)"]
fn a_source_outside_the_output_space_presents_what_the_decoder_would_compute() {
    let Some(gpu) = native_gpu() else {
        return;
    };
    let shaders = shader_library();
    let base = poster();

    // Spread across the ramp rather than at its ends: a transfer curve is
    // nearly flat near black and nearly linear near white, so a mid-tone is
    // what separates one curve from another.
    let probes: [(u8, u8, u8); 5] = [
        (16, 128, 128),
        (64, 128, 128),
        (128, 128, 128),
        (200, 128, 128),
        (82, 90, 240),
    ];
    let spaces = [
        (ColorPrimaries::Bt2020, TransferFunction::Srgb),
        (ColorPrimaries::Bt709, TransferFunction::Gamma22),
        (ColorPrimaries::Bt709, TransferFunction::Gamma28),
        (ColorPrimaries::Bt709, TransferFunction::Linear),
        (ColorPrimaries::Bt2020, TransferFunction::Gamma28),
    ];

    for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb] {
        let mut presenter = Presenter::new(&gpu, &shaders, format);
        for (primaries, transfer) in spaces {
            for (luma, cb, cr) in probes {
                let mut frame = flat_frame(&base, luma, cb, cr);
                frame.color = FrameColor {
                    matrix: ColorMatrix::Bt709,
                    range: ColorRange::Limited,
                    primaries,
                    transfer,
                };
                let expected = frame.to_rgba8().expect("the CPU conversion is the oracle");
                let actual = presenter.present(&gpu, &frame);
                assert_eq!(actual.len(), expected.len());
                for (index, (got, want)) in actual
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(expected.as_chunks::<4>().0)
                    .enumerate()
                {
                    assert!(
                        channels_match(got, want),
                        "{format:?} {primaries:?} {transfer:?} yuv=({luma},{cb},{cr}) \
                         pixel {index}: presented {got:?}, decoder says {want:?}",
                    );
                }
            }
        }
    }
}

/// A rotated source is presented rotated, and by the sampler rather than by a
/// second quad.
///
/// The oracle is `to_rgba8` rotated on the CPU, which is the only reference
/// that can catch the interesting failure: a transform that is self-consistent
/// and turns the picture the wrong way. Both are the same pixels, so a mistake
/// has nowhere to hide in a tolerance.
///
/// The picture is 16 by 8 rather than square on purpose. A square one presents
/// identically whether or not the axes were exchanged, so it would pass
/// against a transform that rotated the sampling and forgot the display size.
#[test]
#[ignore = "requires a GPU adapter (run with --ignored)"]
fn a_rotated_source_presents_turned_by_the_sampler() {
    let Some(gpu) = native_gpu() else {
        return;
    };
    let shaders = shader_library();
    let base = poster();
    const WIDTH: u32 = 16;
    const HEIGHT: u32 = 8;

    let mut presenter = Presenter::new(&gpu, &shaders, TextureFormat::Rgba8Unorm);
    for (rotation, mirrored) in [
        (Rotation::None, false),
        (Rotation::Cw90, false),
        (Rotation::Cw180, false),
        (Rotation::Cw270, false),
        (Rotation::None, true),
        (Rotation::Cw90, true),
    ] {
        let mut frame = ramp_frame(&base, WIDTH, HEIGHT);
        frame.geometry = DisplayGeometry {
            rotation,
            mirrored,
            ..Default::default()
        };
        let coded = [WIDTH as f32, HEIGHT as f32];
        let display = frame.geometry.display_size(coded);
        let (display_width, display_height) = (display[0] as u32, display[1] as u32);
        let coded_pixels = frame.to_rgba8().expect("the CPU conversion is the oracle");

        let actual = presenter.present_with(
            &gpu,
            &frame,
            (display_width, display_height),
            frame.geometry.sample_transform(coded),
        );

        // The same affine the shader was given, applied to each displayed
        // pixel's centre. Every centre lands on a coded texel centre for a
        // quarter turn, so this is a lookup rather than a resampling and the
        // two paths have to agree exactly.
        let m = frame.geometry.sample_transform(coded);
        for row in 0..display_height {
            for column in 0..display_width {
                let u = (column as f32 + 0.5) / display_width as f32;
                let v = (row as f32 + 0.5) / display_height as f32;
                let x = ((m[0] * u + m[2] * v + m[4]) * WIDTH as f32 - 0.5).round() as u32;
                let y = ((m[1] * u + m[3] * v + m[5]) * HEIGHT as f32 - 0.5).round() as u32;
                let from = ((y * WIDTH + x) * 4) as usize;
                let to = ((row * display_width + column) * 4) as usize;
                assert!(
                    channels_match(&actual[to..to + 4], &coded_pixels[from..from + 4]),
                    "{rotation:?} mirrored={mirrored} displayed ({column},{row}) should be coded \
                     ({x},{y}): presented {:?}, decoder says {:?}",
                    &actual[to..to + 4],
                    &coded_pixels[from..from + 4],
                );
            }
        }
    }
}

/// A stream that changes resolution mid-playback keeps presenting.
///
/// One surface key, three sizes, in the order a resolution change arrives.
/// Nothing in the frame path is told a stream is adaptive; what makes this
/// work is that every frame carries its own extent and the uploader
/// reallocates when it moves. Asserting it is what stops that becoming an
/// accident -- a cached texture reused at the wrong size reads the previous
/// picture's rows and shows a picture nothing decoded.
#[test]
#[ignore = "requires a GPU adapter (run with --ignored)"]
fn a_stream_that_changes_resolution_presents_every_size() {
    let Some(gpu) = native_gpu() else {
        return;
    };
    let shaders = shader_library();
    let base = poster();
    let mut presenter = Presenter::new(&gpu, &shaders, TextureFormat::Rgba8Unorm);

    // Up and back down: a grow that reallocates, and a shrink that has to as
    // well rather than presenting the larger texture's stale rows.
    for (width, height) in [(16, 8), (32, 24), (8, 8), (16, 8)] {
        let frame = ramp_frame(&base, width, height);
        let expected = frame.to_rgba8().expect("the CPU conversion is the oracle");
        let actual = presenter.present(&gpu, &frame);
        assert_eq!(actual.len(), expected.len(), "{width}x{height}");
        for (index, (got, want)) in actual
            .as_chunks::<4>()
            .0
            .iter()
            .zip(expected.as_chunks::<4>().0)
            .enumerate()
        {
            assert!(
                channels_match(got, want),
                "{width}x{height} pixel {index}: presented {got:?}, decoder says {want:?}",
            );
        }
    }
}

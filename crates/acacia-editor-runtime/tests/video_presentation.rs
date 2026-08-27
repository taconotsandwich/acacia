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
//! shader library and reads the pixels back, with the decoder's own
//! `to_rgba8` as the oracle -- the editor still converts that way for poster
//! frames, and the two have to be the same picture.
//!
//! `#[ignore]`d like this crate's other GPU tests, so an ordinary package run
//! needs no adapter and the `GpuReadback` tier runs them with `--ignored`.

#![cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-video"
))]

use acacia_gpu::api::TextureFormat;
use acacia_video::{
    ColorMatrix, ColorPrimaries, ColorRange, DisplayGeometry, FrameColor, Rotation,
    TransferFunction,
};

#[path = "video_presentation/frames.rs"]
mod frames;
#[path = "video_presentation/harness.rs"]
mod harness;

use frames::{chroma_is_locally_flat, flat_frame, poster, ramp_frame, with_flat_chroma};
use harness::{channels_match, planes_of, shader_library, wgpu_gpu, Presenter};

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
    let Some(gpu) = wgpu_gpu() else {
        eprintln!("no GPU adapter: skipping video presentation readback");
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
                        .chunks_exact(4)
                        .zip(expected.chunks_exact(4))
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
    let Some(gpu) = wgpu_gpu() else {
        eprintln!("no GPU adapter: skipping video presentation readback");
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
                    .chunks_exact(4)
                    .zip(expected.chunks_exact(4))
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

/// The real decoded frame, which the flat probes cannot stand in for: it has
/// the decoder's own strides, the colour metadata the bitstream signalled, and
/// chroma that actually varies.
///
/// Two passes, because chroma is the one thing the two paths resample
/// differently -- the shader samples the half-resolution planes with linear
/// filtering and `to_rgba8` takes the nearest texel, so they part company at
/// every chroma edge by design. That is smoother, standard, and pinned by the
/// Lane 7 colour contract rather than here.
///
/// So: every pixel of the decoded luma plane is compared with the visible
/// chroma flattened, and the frame as decoded is compared wherever its chroma
/// happens to be locally uniform. The first covers the picture; the second is
/// the only one that reads the decoder's real chroma planes at its real chroma
/// stride.
#[test]
#[ignore = "requires a GPU adapter (run with --ignored)"]
fn the_decoded_fixture_presents_the_pixels_the_decoder_would_compute() {
    let Some(gpu) = wgpu_gpu() else {
        eprintln!("no GPU adapter: skipping video presentation readback");
        return;
    };
    let shaders = shader_library();
    let frame = poster();
    let mut presenter = Presenter::new(&gpu, &shaders, TextureFormat::Rgba8Unorm);

    let flattened = with_flat_chroma(&frame, 100, 160);
    let expected = flattened
        .to_rgba8()
        .expect("the CPU conversion is the oracle");
    let actual = presenter.present(&gpu, &flattened);
    assert_eq!(actual.len(), expected.len());
    for (index, (got, want)) in actual
        .chunks_exact(4)
        .zip(expected.chunks_exact(4))
        .enumerate()
    {
        assert!(
            channels_match(got, want),
            "flattened chroma, pixel {index}: presented {got:?}, decoder says {want:?}",
        );
    }

    let expected = frame.to_rgba8().expect("the CPU conversion is the oracle");
    let actual = presenter.present(&gpu, &frame);
    let planes = planes_of(&frame);
    let mut compared = 0usize;
    for y in 0..frame.height {
        for x in 0..frame.width {
            if !chroma_is_locally_flat(planes, &frame, x, y) {
                continue;
            }
            compared += 1;
            let at = ((y * frame.width + x) * 4) as usize;
            let (got, want) = (&actual[at..at + 4], &expected[at..at + 4]);
            assert!(
                channels_match(got, want),
                "pixel ({x},{y}): presented {got:?}, decoder says {want:?}",
            );
        }
    }
    // A filter that excluded everything would leave the loop above asserting
    // nothing. This fixture's chroma varies over most of the picture and
    // currently leaves 152 pixels of 4096 exactly comparable; the floor is set
    // below that rather than at it, so re-encoding the fixture does not have to
    // reproduce the count to keep the test honest.
    assert!(
        compared >= 100,
        "only {compared} pixels had locally flat chroma; the fixture or the filter changed",
    );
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
    let Some(gpu) = wgpu_gpu() else {
        eprintln!("no GPU adapter: skipping video presentation readback");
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
    let Some(gpu) = wgpu_gpu() else {
        eprintln!("no GPU adapter: skipping video presentation readback");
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
            .chunks_exact(4)
            .zip(expected.chunks_exact(4))
            .enumerate()
        {
            assert!(
                channels_match(got, want),
                "{width}x{height} pixel {index}: presented {got:?}, decoder says {want:?}",
            );
        }
    }
}

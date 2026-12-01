use acacia_gpu::GpuDevice;
use acacia_rhi::TextureFormat;
use acacia_ui_paint::{UiDrawList, UiGradientRamps, UiOverlayDrawList};

use super::{CanvasMode, SIZE, assert_pixel, gallery, pixel, render_configured};

fn gradient(gpu: &GpuDevice, kind: &str, alpha: f32, end_fraction: f32, opacity: f32, effect: &str) -> Vec<u8> {
    let end_alpha = alpha * end_fraction;
    let css = format!(
        "#gradient {{ position: absolute; left: 0; top: 0; \
         width: 64px; height: 64px; background-image: {kind}-gradient(\
         rgba(255,255,255,{alpha}), rgba(24,96,255,{end_alpha})); opacity: {opacity}; {effect} }}"
    );
    authored(gpu, &css, "<div id=\"gradient\"></div>")
}

#[test]
fn faint_gradient_stops_preserve_the_precision_of_equivalent_element_opacity() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for kind in ["linear", "radial", "conic"] {
        for alpha in [0.0, 0.02, 0.2, 1.0] {
            for end_fraction in [0.0, 0.25] {
                for effect in ["", "filter: opacity(100%);"] {
                    let stops = gradient(&gpu, kind, alpha, end_fraction, 1.0, effect);
                    let opacity = gradient(&gpu, kind, 1.0, end_fraction, alpha, effect);
                    for y in 2..62 {
                        for x in 2..62 {
                            assert_pixel(&stops, [x, y], pixel(&opacity, [x, y]), 2);
                        }
                    }
                }
            }
        }
    }
}

/// `css` drawn by the production passes, with the gallery's image hidden.
fn authored(gpu: &GpuDevice, css: &str, markup: &str) -> Vec<u8> {
    let css = format!("#image {{ display: none; }} {css}");
    let mut authored = gallery::authored(&css, markup, false, SIZE);
    let list = authored.remove_resource::<UiDrawList>().unwrap();
    let entries = authored.remove_resource::<UiOverlayDrawList>().unwrap();
    let ramps = authored.remove_resource::<UiGradientRamps>().unwrap();
    render_configured(gpu, list, TextureFormat::Rgba8UnormSrgb, CanvasMode::Overlay, |world| {
        world.insert_resource(entries);
        world.insert_resource(ramps);
    })
}

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];

/// A conic gradient's colour line runs clockwise round its centre from its
/// start angle, so a hard stop a quarter turn in fills one quadrant: from
/// `90deg`, the one between right and down.
#[test]
fn a_conic_gradient_runs_clockwise_from_its_start_angle() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let pixels = authored(
        &gpu,
        "#conic { position: absolute; left: 0; top: 0; width: 64px; height: 64px; \
         background-image: conic-gradient(from 90deg, rgb(255,0,0) 25%, rgb(0,0,255) 25%); }",
        "<div id=\"conic\"></div>",
    );
    assert_pixel(&pixels, [48, 48], RED, 1);
    for point in [[48, 16], [16, 48], [16, 16]] {
        assert_pixel(&pixels, point, BLUE, 1);
    }
}

/// A radial fill: a box masked by a conic gradient with a hard stop shows the
/// sector before the stop and nothing after it, and turning the start angle
/// turns the sector.
#[test]
fn a_conic_mask_shows_the_sector_before_its_hard_stop() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // The box is 48px square at the origin; the quarters are read at their
    // middles, and (56, 56) is outside the box, where nothing is drawn.
    for (from, filled) in [("0deg", [36, 12]), ("180deg", [12, 36])] {
        let pixels = authored(
            &gpu,
            &format!(
                "#fill {{ position: absolute; left: 0; top: 0; width: 48px; height: 48px; \
                 background-color: rgb(255,0,0); \
                 mask-image: conic-gradient(from {from}, black 25%, transparent 25%); }}"
            ),
            "<div id=\"fill\"></div>",
        );
        let undrawn = pixel(&pixels, [56, 56]);
        for point in [[36, 12], [36, 36], [12, 36], [12, 12]] {
            let expected = if point == filled { RED } else { undrawn };
            assert_pixel(&pixels, point, expected, 1);
        }
    }
}

/// A radial gradient measures normalised distance outward from its authored
/// centre to its ending shape, so a hard stop fills an inner disc and shifts
/// cleanly with `at <position>`.
#[test]
fn a_radial_gradient_draws_its_centre_and_edge_stops_radially() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // Centered in 64x64: farthest-corner radius is 32*sqrt(2) ~= 45.25px, so 50% is ~22.6px.
    let centered = authored(
        &gpu,
        "#radial { position: absolute; left: 0; top: 0; width: 64px; height: 64px; \
         background-image: radial-gradient(circle, rgb(255,0,0) 50%, rgb(0,0,255) 50%); }",
        "<div id=\"radial\"></div>",
    );
    assert_pixel(&centered, [32, 32], RED, 1);
    assert_pixel(&centered, [32, 48], RED, 1);
    assert_pixel(&centered, [32, 60], BLUE, 1);
    assert_pixel(&centered, [8, 8], BLUE, 1);

    // `at 25% 50%` shifts center to (16, 32); farthest-corner (64, 0) is ~57.7px, 25% is ~14.4px.
    let shifted = authored(
        &gpu,
        "#radial { position: absolute; left: 0; top: 0; width: 64px; height: 64px; \
         background-image: radial-gradient(circle at 25% 50%, rgb(255,0,0) 25%, rgb(0,0,255) 25%); }",
        "<div id=\"radial\"></div>",
    );
    assert_pixel(&shifted, [16, 32], RED, 1);
    assert_pixel(&shifted, [24, 32], RED, 1);
    assert_pixel(&shifted, [36, 32], BLUE, 1);
    assert_pixel(&shifted, [16, 56], BLUE, 1);
}

use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::EntityBits;
use acacia_gpu::GpuDevice;
use acacia_rhi::TextureFormat;
use acacia_ui_api::{UIAngle, UIImageSampler, UIRadialGradientShape};
use acacia_ui_paint::{
    BatchKind, ClipId, GradientColorSpace, GradientGeometry, GradientStop, NormalizedGradient, UIBatch,
    UICanvasDrawEntry, UIDrawList, UIEffect, UIGradientDrawInstance, UIGradientMask, UIGradientStopGpu, UILayerId,
    UIMaskMode, UIMaskSource, UIOverlayDrawList,
};
use acacia_window::PRIMARY_WINDOW_ID;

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
    let list = authored.remove_resource::<UIDrawList>().unwrap();
    let entries = authored.remove_resource::<UIOverlayDrawList>().unwrap();
    render_configured(gpu, list, TextureFormat::Rgba8UnormSrgb, CanvasMode::Overlay, |world| {
        world.insert_resource(entries);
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

fn render_gradient(gpu: &GpuDevice, gradient: &NormalizedGradient) -> Vec<u8> {
    let mut list = UIDrawList::new();
    let stop_start = list.gradient_stops.len() as u32;
    list.gradient_stops
        .extend(gradient.stops().iter().copied().map(UIGradientStopGpu::from));
    list.gradient_instances.push(UIGradientDrawInstance {
        position: [0.0, 0.0],
        size: [SIZE as f32, SIZE as f32],
        corner_radii: [0.0; 4],
        color: [1.0; 4],
        geometry: gradient.geometry(),
        stop_start,
        stop_count: gradient.stops().len() as u32,
        repeating: gradient.is_repeating(),
        color_space: gradient.color_space(),
    });
    list.batches.push(UIBatch {
        kind: BatchKind::Gradient,
        instance_start: 0,
        instance_count: 1,
        clip: ClipId::ROOT,
        image_source: None,
        image_sampler: UIImageSampler::default(),
        transform: None,
        view_slot: 0,
    });
    render_configured(gpu, list, TextureFormat::Rgba8UnormSrgb, CanvasMode::Overlay, |world| {
        world.insert_resource(UIOverlayDrawList {
            entries: vec![UICanvasDrawEntry {
                entity: acacia_core::Entity::new(0, 1),
                target_window: PRIMARY_WINDOW_ID,
                sort_layer: SortLayer::new(0),
                sort_order: SortOrder::new(0),
                target_camera: None,
                world_placement: None,
                view_index: 0,
                view_count: 1,
                layout_size: [SIZE as f32, SIZE as f32],
                screen_rect: None,
                pixels_per_unit: 1.0,
                world_size: [0.0, 0.0],
                depth_test: false,
                face_camera: false,
                batch_start: 0,
                batch_count: 1,
            }],
        });
    })
}

#[test]
fn repeating_gradient_wraps_periods_analytically_on_gpu() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let geometry = GradientGeometry::Linear {
        angle: UIAngle::radians(std::f32::consts::FRAC_PI_2),
    };
    let gradient = NormalizedGradient::normalize_with(
        geometry,
        &[
            GradientStop {
                color: [1.0, 0.0, 0.0, 1.0],
                position: Some(0.0),
            },
            GradientStop {
                color: [1.0, 0.0, 0.0, 1.0],
                position: Some(0.25),
            },
            GradientStop {
                color: [0.0, 0.0, 1.0, 1.0],
                position: Some(0.25),
            },
            GradientStop {
                color: [0.0, 0.0, 1.0, 1.0],
                position: Some(0.5),
            },
        ],
        true,
        GradientColorSpace::Srgb,
    )
    .unwrap();
    let pixels = render_gradient(&gpu, &gradient);
    // Period is 32px: [0..16) red, [16..32) blue, [32..48) red, [48..64) blue.
    assert_pixel(&pixels, [8, 32], RED, 1);
    assert_pixel(&pixels, [24, 32], BLUE, 1);
    assert_pixel(&pixels, [40, 32], RED, 1);
    assert_pixel(&pixels, [56, 32], BLUE, 1);
}

#[test]
fn gradient_interpolation_color_spaces_render_distinctly_on_gpu() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let geometry = GradientGeometry::Linear {
        angle: UIAngle::radians(std::f32::consts::FRAC_PI_2),
    };
    let stops = [
        GradientStop {
            color: [1.0, 0.0, 0.0, 1.0],
            position: None,
        },
        GradientStop {
            color: [0.0, 0.0, 1.0, 1.0],
            position: None,
        },
    ];
    let srgb = NormalizedGradient::normalize_with(geometry, &stops, false, GradientColorSpace::Srgb).unwrap();
    let lin = NormalizedGradient::normalize_with(geometry, &stops, false, GradientColorSpace::SrgbLinear).unwrap();
    let oklch = NormalizedGradient::normalize_with(geometry, &stops, false, GradientColorSpace::Oklch).unwrap();

    let p_srgb = pixel(&render_gradient(&gpu, &srgb), [32, 32]);
    let p_lin = pixel(&render_gradient(&gpu, &lin), [32, 32]);
    let p_lch = pixel(&render_gradient(&gpu, &oklch), [32, 32]);

    assert!(
        p_srgb[0] < p_lin[0],
        "srgb-linear midpoint brighter than srgb: {p_srgb:?} vs {p_lin:?}"
    );
    assert!(
        p_lch[1] > p_srgb[1] || p_lch[0] != p_srgb[0],
        "oklch sweeps hue cleanly: {p_lch:?}"
    );
}

#[test]
fn analytic_gradient_mask_applies_before_and_with_filter_chain() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mask_grad = NormalizedGradient::normalize(
        GradientGeometry::Radial {
            shape: UIRadialGradientShape::Circle,
            center: [0.5, 0.5],
        },
        &[
            GradientStop {
                color: [1.0, 1.0, 1.0, 1.0],
                position: Some(0.4),
            },
            GradientStop {
                color: [0.0, 0.0, 0.0, 0.0],
                position: Some(0.4),
            },
        ],
    )
    .unwrap();
    let mut list = UIDrawList::new();
    let layer = list.layers.open(UILayerId::ROOT, 0, 3.0);
    list.layers.set_chain(
        layer,
        vec![
            UIEffect::Mask {
                source: UIMaskSource::Gradient(UIGradientMask::new(mask_grad, [64.0, 64.0]).unwrap()),
                mode: UIMaskMode::Alpha,
            },
            UIEffect::Blur(1.0),
        ],
    );
    list.rect_instances.push(acacia_ui_paint::UIRectInstance::solid(
        [0.0, 0.0],
        [64.0, 64.0],
        [1.0, 0.0, 0.0, 1.0],
    ));
    list.batches.push(UIBatch {
        kind: BatchKind::Rect,
        instance_start: 0,
        instance_count: 1,
        clip: ClipId::ROOT,
        image_source: None,
        image_sampler: UIImageSampler::default(),
        transform: None,
        view_slot: 0,
    });
    list.layers.grow(layer, [0.0, 0.0, 64.0, 64.0]);
    list.layers.close(layer, 1);

    let pixels = render_configured(
        &gpu,
        list,
        TextureFormat::Rgba8UnormSrgb,
        CanvasMode::Overlay,
        |world| {
            world.insert_resource(UIOverlayDrawList {
                entries: vec![UICanvasDrawEntry {
                    entity: acacia_core::Entity::new(0, 1),
                    target_window: PRIMARY_WINDOW_ID,
                    sort_layer: SortLayer::new(0),
                    sort_order: SortOrder::new(0),
                    target_camera: None,
                    world_placement: None,
                    view_index: 0,
                    view_count: 1,
                    layout_size: [SIZE as f32, SIZE as f32],
                    screen_rect: None,
                    pixels_per_unit: 1.0,
                    world_size: [0.0, 0.0],
                    depth_test: false,
                    face_camera: false,
                    batch_start: 0,
                    batch_count: 1,
                }],
            });
        },
    );
    assert_pixel(&pixels, [32, 32], RED, 2);
    assert_pixel(&pixels, [4, 4], [0, 0, 0, 255], 2);
}

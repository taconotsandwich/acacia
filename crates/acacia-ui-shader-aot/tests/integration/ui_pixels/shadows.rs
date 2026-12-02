use acacia_gpu::GpuDevice;
use acacia_rhi::TextureFormat;
use acacia_ui_paint::{UiDrawList, UiOverlayDrawList};

use super::{CanvasMode, SIZE, assert_pixel, gallery, pixel, render_configured};

fn shadow(gpu: &GpuDevice, declaration: &str, radius: u32, effect: &str) -> Vec<u8> {
    let css = format!(
        "#image {{ display: none; }} #shadow {{ position: absolute; left: 20px; top: 20px; \
         width: 24px; height: 24px; border-radius: {radius}px; box-shadow: {declaration}; {effect} }}"
    );
    let mut authored = gallery::authored(&css, "<div id=\"shadow\"></div>", false, SIZE);
    let list = authored.remove_resource::<UiDrawList>().unwrap();
    let entries = authored.remove_resource::<UiOverlayDrawList>().unwrap();
    render_configured(gpu, list, TextureFormat::Rgba8Unorm, CanvasMode::Overlay, |world| {
        world.insert_resource(entries);
    })
}

#[test]
fn outset_shadow_blur_fades_before_its_drawing_bounds() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for blur in [4u32, 8, 16] {
        for radius in [0, 6] {
            for effect in ["", "filter: opacity(100%);"] {
                let pixels = shadow(&gpu, &format!("0 0 {blur}px white"), radius, effect);
                if blur < 12 {
                    let edge = 20 - (blur * 3) / 2 - 1;
                    assert_pixel(&pixels, [edge, 32], [0, 0, 0, 255], 2);
                    assert_pixel(&pixels, [63 - edge, 32], [0, 0, 0, 255], 2);
                } else {
                    assert!(pixel(&pixels, [0, 32])[0] <= 3);
                }
                let outside = pixel(&pixels, [19, 32])[0];
                assert!(outside > 0 && outside < 128, "blur={blur}: {outside}");
                // Outset shadows cut out pixels inside the transparent element's border box.
                assert_pixel(&pixels, [20, 32], [0, 0, 0, 255], 1);
                assert_pixel(&pixels, [32, 32], [0, 0, 0, 255], 1);
            }
        }
    }
}

#[test]
fn shadow_spread_and_offset_move_the_shape_without_moving_its_falloff() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for spread in [-4i32, 0, 4] {
        let pixels = shadow(&gpu, &format!("3px 2px 8px {spread}px white"), 0, "");
        assert_pixel(&pixels, [35, 34], [0, 0, 0, 255], 1);
        let right = (47 + spread) as u32;
        if spread >= 0 {
            assert!(pixel(&pixels, [right - 1, 34])[0] > 128);
            assert!(pixel(&pixels, [right, 34])[0] < 128);
            assert_pixel(&pixels, [right + 12, 34], [0, 0, 0, 255], 2);
        } else {
            let outside_box = pixel(&pixels, [44, 34])[0];
            assert!(outside_box > 0 && outside_box < 128, "spread={spread}: {outside_box}");
            assert_pixel(&pixels, [right + 12, 34], [0, 0, 0, 255], 2);
        }
        if spread == 4 {
            assert!(pixel(&pixels, [19, 34])[0] > 128);
            assert!(pixel(&pixels, [18, 34])[0] < 128);
            assert_pixel(&pixels, [20, 34], [0, 0, 0, 255], 1);
        }
    }
}

#[test]
fn sharp_and_inset_shadows_keep_their_existing_bounds() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let sharp = shadow(&gpu, "0 0 0 white", 0, "");
    assert_pixel(&sharp, [19, 32], [0, 0, 0, 255], 1);
    assert_pixel(&sharp, [21, 32], [0, 0, 0, 255], 1);
    let sharp_spread = shadow(&gpu, "0 0 0 2px white", 0, "");
    assert_pixel(&sharp_spread, [17, 32], [0, 0, 0, 255], 1);
    assert_pixel(&sharp_spread, [19, 32], [255; 4], 1);
    assert_pixel(&sharp_spread, [21, 32], [0, 0, 0, 255], 1);

    let inset = shadow(&gpu, "inset 0 0 8px white", 0, "");
    assert_pixel(&inset, [19, 32], [0, 0, 0, 255], 1);
    assert_pixel(&inset, [32, 32], [0, 0, 0, 255], 1);
    assert!(pixel(&inset, [20, 32])[0] > 0);
}

#[test]
fn transformed_effect_layers_retain_the_rounded_shadow_halo() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let plain = shadow(&gpu, "0 0 8px white", 6, "");
    let translated = shadow(&gpu, "0 0 8px white", 6, "translate: 4px; filter: opacity(100%);");
    assert!(pixel(&plain, [19, 20])[0] < pixel(&plain, [19, 32])[0]);
    for y in 8..56 {
        for x in 8..56 {
            assert_pixel(&translated, [x + 4, y], pixel(&plain, [x, y]), 2);
        }
    }
}

#[test]
fn layered_shadows_keep_the_first_authored_shadow_on_top() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for effect in ["", "filter: opacity(100%);"] {
        let pixels = shadow(&gpu, "0 0 0 2px black, 0 0 0 6px white", 12, effect);
        assert_pixel(&pixels, [19, 32], [0, 0, 0, 255], 1);
        assert_pixel(&pixels, [15, 32], [255; 4], 1);
        let inset = shadow(&gpu, "inset 0 0 8px red, inset 0 0 8px blue", 0, effect);
        let edge = pixel(&inset, [20, 32]);
        assert!(
            edge[0] > edge[2],
            "the first inset shadow must be above the second: {edge:?}"
        );
    }
}

#[test]
fn spread_preserves_circular_shadow_contours() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for effect in ["", "filter: opacity(100%);"] {
        let pixels = shadow(&gpu, "0 0 0 6px white", 12, effect);
        assert_pixel(&pixels, [17, 18], [0, 0, 0, 255], 1);
        assert_pixel(&pixels, [15, 32], [255; 4], 1);
        assert_pixel(&pixels, [32, 32], [0, 0, 0, 255], 1);
        let contracted = shadow(&gpu, "0 0 0 -6px white", 12, effect);
        assert_pixel(&contracted, [27, 32], [0, 0, 0, 255], 1);
        assert_pixel(&contracted, [26, 26], [0, 0, 0, 255], 1);
        let collapsed = shadow(&gpu, "0 0 8px -12px white", 12, effect);
        assert_pixel(&collapsed, [32, 32], [0, 0, 0, 255], 1);
    }
}

#[test]
fn inset_shadow_respects_spread_offset_and_inner_padding_clip() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let spread_ring = shadow(&gpu, "inset 0 0 0 6px white", 12, "");
    assert_pixel(&spread_ring, [25, 32], [255; 4], 1);
    assert_pixel(&spread_ring, [26, 26], [255; 4], 1);
    assert_pixel(&spread_ring, [28, 28], [0, 0, 0, 255], 1);
    assert_pixel(&spread_ring, [32, 32], [0, 0, 0, 255], 1);
    assert_pixel(&spread_ring, [21, 21], [0, 0, 0, 255], 1);

    let offset = shadow(&gpu, "inset 8px 0 0 white", 10, "");
    assert_pixel(&offset, [21, 32], [255; 4], 1);
    assert_pixel(&offset, [35, 32], [0, 0, 0, 255], 1);
    assert_pixel(&offset, [19, 32], [0, 0, 0, 255], 1);
    assert_pixel(&offset, [45, 32], [0, 0, 0, 255], 1);
    assert_pixel(&offset, [20, 21], [0, 0, 0, 255], 1);

    let full = shadow(&gpu, "inset 0 0 0 14px white", 0, "");
    assert_pixel(&full, [32, 32], [255; 4], 1);
    assert_pixel(&full, [19, 32], [0, 0, 0, 255], 1);

    let bordered = shadow(
        &gpu,
        "inset 0 0 0 4px #ff0000",
        10,
        "border-width: 4px; border-style: solid; border-color: #0000ff;",
    );
    assert_pixel(&bordered, [21, 32], [0, 0, 255, 255], 1);
    assert_pixel(&bordered, [25, 32], [255, 0, 0, 255], 1);
    assert_pixel(&bordered, [32, 32], [0, 0, 0, 255], 1);
}

#[test]
fn outset_shadow_never_shows_behind_translucent_background() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let pixels = shadow(&gpu, "0 0 0 4px #ff0000", 0, "background-color: rgba(0, 0, 255, 0.5);");
    assert_pixel(&pixels, [18, 32], [255, 0, 0, 255], 1);
    assert_pixel(&pixels, [32, 32], [0, 0, 128, 255], 2);
}

use acacia_gpu::{GpuDevice, TextureFormat};
use acacia_ui_paint::{UiDrawList, UiOverlayDrawList};

use super::{assert_pixel, gallery, pixel, render_configured, CanvasMode, SIZE};

fn shadow(gpu: &GpuDevice, declaration: &str, radius: u32, effect: &str) -> Vec<u8> {
    let css = format!(
        "#image {{ display: none; }} #shadow {{ position: absolute; left: 20px; top: 20px; \
         width: 24px; height: 24px; border-radius: {radius}px; box-shadow: {declaration}; {effect} }}"
    );
    let mut authored = gallery::authored(&css, "<div id=\"shadow\"></div>", false, SIZE);
    let list = authored.remove_resource::<UiDrawList>().unwrap();
    let entries = authored.remove_resource::<UiOverlayDrawList>().unwrap();
    render_configured(
        gpu,
        list,
        TextureFormat::Rgba8Unorm,
        CanvasMode::Overlay,
        |world| {
            world.insert_resource(entries);
        },
    )
}

#[test]
fn outset_shadow_blur_fades_before_its_drawing_bounds() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for blur in [4, 8, 16] {
        for radius in [0, 6] {
            for effect in ["", "filter: opacity(100%);"] {
                let pixels = shadow(&gpu, &format!("0 0 {blur}px white"), radius, effect);
                let edge = 20 - blur;
                assert_pixel(&pixels, [edge, 32], [0, 0, 0, 255], 2);
                assert_pixel(&pixels, [63 - edge, 32], [0, 0, 0, 255], 2);
                let outside = pixel(&pixels, [19, 32])[0];
                let inside = pixel(&pixels, [20, 32])[0];
                assert!(outside > 0 && outside < 128, "blur={blur}: {outside}");
                assert!(inside > 128 && inside < 255, "blur={blur}: {inside}");
                assert_pixel(&pixels, [32, 32], [255; 4], 1);
            }
        }
    }
}

#[test]
fn shadow_spread_and_offset_move_the_shape_without_moving_its_falloff() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for spread in [-4, 0, 4] {
        let pixels = shadow(&gpu, &format!("3px 2px 8px {spread}px white"), 0, "");
        let left = (23 - spread) as u32;
        assert_pixel(&pixels, [left - 8, 34], [0, 0, 0, 255], 2);
        assert!(pixel(&pixels, [left - 1, 34])[0] < 128);
        assert!(pixel(&pixels, [left, 34])[0] > 128);
        assert_pixel(&pixels, [35, 34], [255; 4], 1);
    }
}

#[test]
fn sharp_and_inset_shadows_keep_their_existing_bounds() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let sharp = shadow(&gpu, "0 0 0 white", 0, "");
    assert_pixel(&sharp, [19, 32], [0, 0, 0, 255], 1);
    assert_pixel(&sharp, [21, 32], [255; 4], 1);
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
    let translated = shadow(
        &gpu,
        "0 0 8px white",
        6,
        "translate: 4px; filter: opacity(100%);",
    );
    assert!(pixel(&plain, [20, 20])[0] < pixel(&plain, [20, 32])[0]);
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
        let contracted = shadow(&gpu, "0 0 0 -6px white", 12, effect);
        assert_pixel(&contracted, [27, 32], [255; 4], 1);
        assert_pixel(&contracted, [26, 26], [0, 0, 0, 255], 1);
        let collapsed = shadow(&gpu, "0 0 8px -12px white", 12, effect);
        assert_pixel(&collapsed, [32, 32], [0, 0, 0, 255], 1);
    }
}

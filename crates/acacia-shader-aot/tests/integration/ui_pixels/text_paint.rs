//! What `text-stroke` and `text-shadow` put on screen: the stroke colour along
//! each glyph's outline, reaching past the fill and drawn over its edge, and
//! a hard copy of the glyphs moved behind them.

use super::{CanvasMode, SIZE, gallery, render_configured};
use acacia_ui_paint::{UiDrawList, UiOverlayDrawList};

/// One white 44px "H" on the canvas's black, with `extra` added to its rule.
fn label(gpu: &acacia_gpu::GpuDevice, extra: &str) -> Vec<u8> {
    let css = format!(
        "#image {{ display: none; }} #label {{ position: absolute; left: 4px; top: 4px; font-size: 44px; line-height: 52px; color: white; {extra} }}"
    );
    let mut fixture = gallery::authored(&css, "<span id=\"label\">H</span>", false, SIZE);
    let list = fixture.remove_resource::<UiDrawList>().unwrap();
    assert!(!list.text_instances.is_empty());
    let entries = fixture.remove_resource::<UiOverlayDrawList>().unwrap();
    let atlas = fixture
        .remove_resource::<acacia_ui_text::GlyphAtlas>()
        .unwrap();
    render_configured(
        gpu,
        list,
        acacia_gpu::TextureFormat::Rgba8Unorm,
        CanvasMode::Overlay,
        |world| {
            world.insert_resource(entries);
            world.insert_resource(atlas);
            world.insert_resource(acacia_window::WindowState {
                width: SIZE,
                height: SIZE,
                scale_factor: 1.0,
                ..Default::default()
            });
        },
    )
}

fn is_red(pixel: &[u8; 4]) -> bool {
    pixel[0] > 192 && pixel[1] < 64 && pixel[2] < 64
}

#[test]
fn a_text_stroke_paints_its_colour_along_the_outline() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let plain = label(&gpu, "");
    let stroked = label(&gpu, "text-stroke: 2px red;");
    let plain = plain.as_chunks::<4>().0;
    let stroked = stroked.as_chunks::<4>().0;
    assert!(
        plain.iter().any(|pixel| pixel[..3] == [255, 255, 255]),
        "the fill must be visible"
    );
    assert!(!plain.iter().any(is_red), "white text paints no red");

    // Half the pen lies outside the outline, where the fill left the canvas
    // black; the other half lies over the fill's edge, which the stroke covers.
    let outside = plain
        .iter()
        .zip(stroked)
        .filter(|(plain, stroked)| plain[..3] == [0, 0, 0] && is_red(stroked))
        .count();
    let over_fill = plain
        .iter()
        .zip(stroked)
        .filter(|(plain, stroked)| plain[..] == [255, 255, 255, 255] && is_red(stroked))
        .count();
    assert!(
        outside > 40,
        "the stroke reaches past the fill: {outside} red pixels outside it"
    );
    assert!(
        over_fill > 20,
        "the stroke is drawn over the fill's edge: {over_fill} red pixels on it"
    );
    assert!(
        stroked
            .iter()
            .any(|pixel| pixel[..] == [255, 255, 255, 255]),
        "a 2px pen leaves the middle of a 44px stem filled"
    );
}

#[test]
fn a_text_shadow_is_the_glyph_moved_behind_it() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let plain = label(&gpu, "");
    let shadowed = label(&gpu, "text-shadow: 6px 6px red;");
    let plain = plain.as_chunks::<4>().0;
    let shadowed = shadowed.as_chunks::<4>().0;
    let side = SIZE as usize;

    let mut red = 0;
    for (index, pixel) in shadowed.iter().enumerate() {
        if !is_red(pixel) {
            continue;
        }
        red += 1;
        let (x, y) = (index % side, index / side);
        assert!(
            x >= 6 && y >= 6,
            "red at ({x}, {y}) casts from off the canvas"
        );
        let caster = plain[(y - 6) * side + (x - 6)];
        assert_ne!(
            caster[..3],
            [0, 0, 0],
            "red at ({x}, {y}) has no glyph 6px up and left of it to cast it"
        );
    }
    assert!(
        red > 40,
        "the shadow shows past the glyph: {red} red pixels"
    );
    for (plain, shadowed) in plain.iter().zip(shadowed) {
        if plain[..] == [255, 255, 255, 255] {
            assert_eq!(
                shadowed[..],
                [255, 255, 255, 255],
                "the glyph is drawn over its own shadow"
            );
        }
    }
}

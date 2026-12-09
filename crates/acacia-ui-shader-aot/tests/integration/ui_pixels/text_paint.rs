//! What `-webkit-text-stroke`, `text-shadow`, `font-size-fit`, text ranges and a
//! script's selection put on screen: the stroke colour along each glyph's
//! outline, reaching past the fill and drawn over its edge, a copy of the
//! glyphs moved behind them, hard or fading out from them, a line shrunk into
//! the box it was too wide for, and a run of a field drawn in its class's
//! colour or its selection's.

use std::ops::Range;

use super::{CanvasMode, SIZE, gallery, render_configured};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_mount::{MountedUiInstance, UiDocumentStore};
use acacia_ui_paint::{UiDrawList, UiOverlayDrawList};
use {
    acacia_ui_draw::ui_paint_system, acacia_ui_mount::systems::layout::ui_layout_system,
    acacia_ui_mount::systems::style::ui_style_resolution_system,
    acacia_ui_mount::systems::text::ui_text_shaping_system,
};

/// `text` in white 44px glyphs on the canvas's black, its left edge 4px in,
/// with `extra` added to its rule.
fn label(gpu: &acacia_gpu::GpuDevice, text: &str, extra: &str) -> Vec<u8> {
    let css = format!(
        "#image {{ display: none; }} #label {{ position: absolute; left: 4px; top: 4px; font-size: 44px; line-height: 52px; color: white; {extra} }}"
    );
    let html = format!("<span id=\"label\">{text}</span>");
    draw(gpu, gallery::authored(&css, &html, false, SIZE))
}

/// A field holding "HHH" in white 20px glyphs, 2px in, with `ranges` put on
/// it; the class `hot` paints red.
fn field(gpu: &acacia_gpu::GpuDevice, ranges: &[(Range<usize>, &str)]) -> Vec<u8> {
    field_with(gpu, "", |state, _| {
        let element = state.element_handle("field").unwrap();
        acacia_ui_mount::set_presentation_text_ranges(state, element, ranges).unwrap();
    })
}

/// The field [`field`] draws, with `extra` added to the sheet and `prepare`
/// run on its mounted document and canvas before the frame.
fn field_with(gpu: &acacia_gpu::GpuDevice, extra: &str, prepare: impl Fn(&mut MountedUiInstance, Entity)) -> Vec<u8> {
    let css = format!(
        "#image {{ display: none; }} \
        #field {{ position: absolute; left: 2px; top: 4px; width: 60px; height: 30px; \
        padding: 0; border-width: 0; background-color: transparent; font-size: 20px; line-height: 30px; color: white; }} \
        .hot {{ color: red; }} {extra}"
    );
    let mut fixture = gallery::authored(
        &css,
        r#"<input id="field" type="text" value="HHH"></input>"#,
        false,
        SIZE,
    );
    for (canvas, state) in fixture.resource_mut::<UiDocumentStore>().iter_mut() {
        prepare(state, *canvas);
    }
    ui_style_resolution_system(&mut fixture);
    ui_layout_system(&mut fixture);
    ui_text_shaping_system(&mut fixture);
    ui_paint_system(&mut fixture);
    draw(gpu, fixture)
}

fn draw(gpu: &acacia_gpu::GpuDevice, mut fixture: World) -> Vec<u8> {
    let list = fixture.remove_resource::<UiDrawList>().unwrap();
    assert!(!list.text_instances.is_empty());
    let entries = fixture.remove_resource::<UiOverlayDrawList>().unwrap();
    let atlas = fixture.remove_resource::<acacia_ui_text::GlyphAtlas>().unwrap();
    render_configured(
        gpu,
        list,
        acacia_rhi::TextureFormat::Rgba8Unorm,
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
    let plain = label(&gpu, "H", "");
    let stroked = label(&gpu, "H", "-webkit-text-stroke: 2px red;");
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
        stroked.iter().any(|pixel| pixel[..] == [255, 255, 255, 255]),
        "a 2px pen leaves the middle of a 44px stem filled"
    );
}

#[test]
fn a_text_shadow_is_the_glyph_moved_behind_it() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let plain = label(&gpu, "H", "");
    let shadowed = label(&gpu, "H", "text-shadow: 6px 6px red;");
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
        assert!(x >= 6 && y >= 6, "red at ({x}, {y}) casts from off the canvas");
        let caster = plain[(y - 6) * side + (x - 6)];
        assert_ne!(
            caster[..3],
            [0, 0, 0],
            "red at ({x}, {y}) has no glyph 6px up and left of it to cast it"
        );
    }
    assert!(red > 40, "the shadow shows past the glyph: {red} red pixels");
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

/// A blurred shadow is the hard one with its edge spread: it reaches past
/// where the hard one cuts off and thins inside it, and the glyph over it is
/// not blurred with it.
#[test]
fn a_blurred_text_shadow_fades_where_a_hard_one_cuts() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let plain = label(&gpu, "H", "");
    let hard = label(&gpu, "H", "text-shadow: 6px 6px red;");
    let blurred = label(&gpu, "H", "text-shadow: 6px 6px 4px red;");
    let plain = plain.as_chunks::<4>().0;
    let hard = hard.as_chunks::<4>().0;
    let blurred = blurred.as_chunks::<4>().0;
    let tinted = |pixel: &[u8; 4]| pixel[0] >= 8 && pixel[1] < 8 && pixel[2] < 8;

    let beyond = hard
        .iter()
        .zip(blurred)
        .filter(|(hard, blurred)| hard[..3] == [0, 0, 0] && tinted(blurred))
        .count();
    assert!(
        beyond > 20,
        "the blur spreads past the hard shadow's edge: {beyond} red pixels"
    );
    let thinned = hard
        .iter()
        .zip(blurred)
        .filter(|(hard, blurred)| is_red(hard) && tinted(blurred) && blurred[0] < 192)
        .count();
    assert!(
        thinned > 20,
        "the blur thins the shadow inside that edge: {thinned} faded pixels"
    );
    for (plain, blurred) in plain.iter().zip(blurred) {
        if plain[..] == [255, 255, 255, 255] {
            assert_eq!(
                blurred[..],
                [255, 255, 255, 255],
                "the glyph is drawn sharp over its own shadow"
            );
        }
    }
}

/// Transparent text casts its blurred shadow without drawing foreground ink, and
/// translucent text casts its shadow at full strength rather than faded by the
/// foreground alpha.
#[test]
fn transparent_and_translucent_text_cast_full_blurred_shadows() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let opaque = label(&gpu, "H", "text-shadow: 6px 6px 4px red;");
    let transparent = label(&gpu, "H", "color: transparent; text-shadow: 6px 6px 4px red;");
    let translucent = label(
        &gpu,
        "H",
        "color: rgba(255, 255, 255, 0.5); text-shadow: 6px 6px 4px red;",
    );
    let plain = label(&gpu, "H", "");

    let plain = plain.as_chunks::<4>().0;
    let opaque = opaque.as_chunks::<4>().0;
    let transparent = transparent.as_chunks::<4>().0;
    let translucent = translucent.as_chunks::<4>().0;

    assert!(
        !transparent.iter().any(|pixel| pixel[1] > 8 || pixel[2] > 8),
        "color: transparent must draw no white foreground pixels"
    );
    let tinted = |pixel: &[u8; 4]| pixel[0] >= 8 && pixel[1] < 8 && pixel[2] < 8;
    let red_pixels = transparent.iter().filter(|pixel| tinted(pixel)).count();
    let bright_red = transparent.iter().filter(|pixel| is_red(pixel)).count();
    assert!(
        red_pixels > 150 && bright_red > 10,
        "transparent text must still cast a full blurred red shadow: {red_pixels} tinted, {bright_red} bright"
    );
    for ((plain, opaque), (transparent, translucent)) in
        plain.iter().zip(opaque).zip(transparent.iter().zip(translucent))
    {
        if plain[..3] == [0, 0, 0] {
            for channel in 0..4 {
                assert!(
                    transparent[channel].abs_diff(opaque[channel]) <= 2,
                    "transparent blurred shadow must match opaque cast outside foreground: \
                     opaque={opaque:?}, transparent={transparent:?}"
                );
                assert!(
                    translucent[channel].abs_diff(opaque[channel]) <= 2,
                    "translucent blurred shadow must match opaque cast outside foreground: \
                     opaque={opaque:?}, translucent={translucent:?}"
                );
            }
        }
    }
}

#[test]
fn a_fitted_line_shrinks_into_its_box() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let line = "width: 24px; white-space: nowrap;";
    let unfitted = label(&gpu, "HHH", line);
    let fitted = label(&gpu, "HHH", &format!("{line} font-size-fit: 4px 44px;"));
    let side = SIZE as usize;
    // The rightmost column any glyph lights.
    let right_edge = |pixels: &[u8]| {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, pixel)| pixel[..3] != [0, 0, 0])
            .map(|(index, _)| index % side)
            .max()
    };
    let unfitted = right_edge(&unfitted).expect("the unfitted line is drawn");
    let fitted = right_edge(&fitted).expect("the fitted line is drawn");
    // The box spans columns 4 to 27.
    assert!(
        unfitted > 27,
        "at 44px the line runs past its box: its ink ends at column {unfitted}"
    );
    assert!(
        fitted <= 27,
        "the fitted line stays in its box: its ink ends at column {fitted}"
    );
    assert!(
        fitted >= 20,
        "the fitted line takes the largest size that fits, not the smallest: \
         its ink ends at column {fitted}"
    );
}

#[test]
fn a_text_range_paints_its_run_in_its_class_colour() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let plain = field(&gpu, &[]);
    let ranged = field(&gpu, &[(1..2, "hot")]);
    assert_only_the_middle_letter_is_red(&plain, &ranged);
}

#[test]
fn geometric_precision_scales_crisp_sdf_while_small_screen_text_stays_bitmap() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let draw_small = |css_extra: &str| {
        let css = format!(
            "#image {{ display: none; }} \
             #label {{ position: absolute; left: 2px; top: 2px; font-size: 10px; line-height: 12px; \
             color: white; {css_extra} }}"
        );
        let mut fixture = gallery::authored(&css, r#"<span id="label">O</span>"#, false, SIZE);
        ui_style_resolution_system(&mut fixture);
        ui_layout_system(&mut fixture);
        ui_text_shaping_system(&mut fixture);
        ui_paint_system(&mut fixture);
        let has_sdf = !fixture.resource::<UiDrawList>().text_sdf_ranges.is_empty();
        (draw(&gpu, fixture), has_sdf)
    };

    let (small_auto, small_auto_sdf) = draw_small("text-rendering: auto;");
    let (small_speed, small_speed_sdf) = draw_small("text-rendering: optimizeSpeed;");
    assert!(!small_auto_sdf && !small_speed_sdf, "small screen text stays bitmap");
    assert_eq!(
        small_auto, small_speed,
        "unscaled auto screen text uses bitmap identically"
    );

    let zoom = "transform-origin: top left; transform: scale(6);";
    let (zoomed_bitmap, bitmap_sdf) = draw_small(&format!("text-rendering: optimizeSpeed; {zoom}"));
    let (zoomed_sdf, geo_sdf) = draw_small(&format!("text-rendering: geometricPrecision; {zoom}"));
    assert!(!bitmap_sdf && geo_sdf, "geometricPrecision emits SDF ranges");

    let mid_grey = |pixels: &[u8]| {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] >= 20 && px[0] <= 235)
            .count()
    };
    let solid_white = |pixels: &[u8]| {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] >= 250 && px[1] >= 250 && px[2] >= 250)
            .count()
    };
    let sdf_grey = mid_grey(&zoomed_sdf);
    let bmp_grey = mid_grey(&zoomed_bitmap);
    let sdf_solid = solid_white(&zoomed_sdf);
    assert!(
        sdf_solid > 100,
        "zoomed geometricPrecision must fill crisp solid strokes: {sdf_solid}"
    );
    assert!(
        sdf_grey * 2 < bmp_grey,
        "zoomed SDF edge band ({sdf_grey} mid-grey pixels) must stay much sharper than upscaled bitmap ({bmp_grey})"
    );
}

/// A selection a script makes in a focused field is drawn in the colour its
/// `::selection` rule declares, over the run it names and nothing else.
#[test]
fn a_selection_a_script_makes_paints_its_run_in_the_selection_colour() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let plain = field(&gpu, &[]);
    let selected = field_with(&gpu, "#field::selection { color: red; }", |state, canvas| {
        let element = state.element_handle("field").unwrap();
        acacia_ui_mount::try_presentation_focus(state, None, canvas, element).unwrap();
        acacia_ui_mount::set_presentation_text_selection(state, element, 2, 1).unwrap();
    });
    assert_only_the_middle_letter_is_red(&plain, &selected);
}

/// `plain` draws "HHH" white and `marked` draws the same field with its middle
/// letter red and the letters either side still white.
fn assert_only_the_middle_letter_is_red(plain: &[u8], marked: &[u8]) {
    let side = SIZE as usize;
    let columns = |pixels: &[u8], lit: fn(&[u8; 4]) -> bool| -> Vec<usize> {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, pixel)| lit(pixel))
            .map(|(index, _)| index % side)
            .collect()
    };
    let white = |pixel: &[u8; 4]| pixel[..3] == [255, 255, 255];
    let ink = columns(plain, white);
    assert!(!ink.is_empty(), "the field's value is drawn");
    assert!(columns(plain, is_red).is_empty(), "white text paints no red");

    let red = columns(marked, is_red);
    assert!(red.len() > 20, "the run is drawn red: {} pixels", red.len());
    let (left, right) = (ink.iter().min().unwrap(), ink.iter().max().unwrap());
    let (red_left, red_right) = (red.iter().min().unwrap(), red.iter().max().unwrap());
    assert!(
        red_left > &(left + 4) && red_right + 4 < *right,
        "only the middle letter is red: red spans {red_left}..={red_right} of {left}..={right}"
    );
    let still_white = columns(marked, white);
    assert!(
        still_white.iter().any(|x| x < red_left) && still_white.iter().any(|x| x > red_right),
        "the letters either side keep the field's colour"
    );
}

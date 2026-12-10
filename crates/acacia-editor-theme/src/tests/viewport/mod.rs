use std::collections::BTreeSet;

use super::{
    AXIS_X, AXIS_Y, AXIS_Z, CANVAS_BG, GUIDE_ALPHA, VIEWPORT_COLOR_TOKENS, VIEWPORT_THEME_CSS, ViewportPalette,
    rgba_f32, rgba_u8, with_alpha,
};
use crate::{ACCENT, DIM_TEXT, ERROR_TEXT, FAINT_TEXT, INFO_TEXT, OK_TEXT, Rgba8, TEXT, THEME_CSS, WARN_TEXT};

fn hex(color: Rgba8) -> String {
    format!("#{:02x}{:02x}{:02x}", color.red, color.green, color.blue)
}

#[test]
fn viewport_color_tokens_are_opaque_unique_and_written_as_css() {
    let mut names = BTreeSet::new();
    for (name, color) in VIEWPORT_COLOR_TOKENS {
        assert!(names.insert(name), "duplicate viewport token name `{name}`");
        assert!(
            name.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'-'),
            "viewport token name is not a style identifier: `{name}`"
        );
        assert_eq!(color.alpha, 0xff, "viewport token `{name}` is not opaque");
        let declaration = format!("--{name}: {};", hex(color));
        assert!(
            VIEWPORT_THEME_CSS.contains(&declaration),
            "VIEWPORT_THEME_CSS lacks `{declaration}`"
        );
    }
    assert_eq!(VIEWPORT_THEME_CSS.matches("--").count(), VIEWPORT_COLOR_TOKENS.len());
    assert!(VIEWPORT_THEME_CSS.starts_with("html, body {"));
}

#[test]
fn theme_css_agrees_with_every_viewport_token_it_declares() {
    for (name, color) in VIEWPORT_COLOR_TOKENS {
        let property = format!("--{name}:");
        if let Some(start) = THEME_CSS.find(&property) {
            let value = THEME_CSS[start + property.len()..]
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            assert_eq!(
                value,
                hex(color),
                "THEME_CSS and the viewport tokens disagree on `{name}`"
            );
        }
    }
}

#[test]
fn palette_takes_the_theme_tokens() {
    let palette = ViewportPalette::from_theme();
    assert_eq!(
        palette,
        ViewportPalette {
            axis_x: AXIS_X,
            axis_y: AXIS_Y,
            axis_z: AXIS_Z,
            text: TEXT,
            text_2: DIM_TEXT,
            text_3: FAINT_TEXT,
            accent: ACCENT,
            ok: OK_TEXT,
            warn: WARN_TEXT,
            danger: ERROR_TEXT,
            info: INFO_TEXT,
            bg_canvas: CANVAS_BG,
        }
    );
    assert_eq!(palette.axes(), [AXIS_X, AXIS_Y, AXIS_Z]);
    assert_eq!(rgba_u8(AXIS_X), [0xff, 0x6b, 0x6b, 0xff]);
    assert_eq!(rgba_u8(CANVAS_BG), [0x11, 0x12, 0x18, 0xff]);
}

#[test]
fn guides_are_dim_text_until_selected() {
    let palette = ViewportPalette::from_theme();
    assert_eq!(palette.guide(true), ACCENT);
    let idle = palette.guide(false);
    assert_eq!(rgba_u8(idle)[..3], rgba_u8(DIM_TEXT)[..3]);
    assert_eq!(idle.alpha, (GUIDE_ALPHA * 255.0).round() as u8);
    assert_eq!(idle.alpha, 191);
}

#[test]
fn alpha_is_clamped_and_rounded_to_a_byte() {
    let color = Rgba8::new(10, 20, 30, 40);
    assert_eq!(with_alpha(color, 0.5), Rgba8::new(10, 20, 30, 128));
    assert_eq!(with_alpha(color, 0.22), Rgba8::new(10, 20, 30, 56));
    assert_eq!(with_alpha(color, 2.0).alpha, 255);
    assert_eq!(with_alpha(color, -1.0).alpha, 0);
}

#[test]
fn bytes_and_normalized_channels_keep_channel_order() {
    let color = Rgba8::new(255, 0, 51, 102);
    assert_eq!(rgba_u8(color), [255, 0, 51, 102]);
    assert_eq!(rgba_f32(color), [1.0, 0.0, 0.2, 0.4]);
}

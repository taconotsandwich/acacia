//! CSS Color 4 parsing, colour-space conversions, `color-mix()`, and `currentcolor` token resolution.

use std::ops::Range;

use acacia_core::Color;
use cssparser::{ParseError, Parser, Token};

use crate::property::{ColorOrCurrent, GradientColorSpace, HueInterpolation, SvgPaint};

/// `<color>`: hex, named keyword, `transparent`, `rgb()`/`rgba()`, `hsl()`/`hsla()`,
/// `hwb()`, `oklab()`, `oklch()`, `color(...)`, or `color-mix(...)`.
pub(crate) fn parse_color<'i>(input: &mut Parser<'i>) -> Result<Color, ()> {
    let token = input.next().map_err(|_| ())?;
    match token {
        Token::Hash(value) | Token::IDHash(value) => {
            let (r, g, b, a) = cssparser::color::parse_hash_color(value.as_bytes()).map_err(|_| ())?;
            Ok(Color {
                r: f32::from(r) / 255.0,
                g: f32::from(g) / 255.0,
                b: f32::from(b) / 255.0,
                a,
            })
        }
        Token::Ident(name) => {
            if name.eq_ignore_ascii_case("transparent") {
                return Ok(Color::CLEAR);
            }
            let (r, g, b) = cssparser::color::parse_named_color(name).map_err(|_| ())?;
            Ok(Color {
                r: f32::from(r) / 255.0,
                g: f32::from(g) / 255.0,
                b: f32::from(b) / 255.0,
                a: 1.0,
            })
        }
        Token::Function(name) => {
            let lower = name.as_ref().to_ascii_lowercase();
            input
                .parse_nested_block(|inner| {
                    Ok::<Option<Color>, ParseError<()>>(parse_color_function(&lower, inner).ok())
                })
                .map_err(|_: ParseError<()>| ())?
                .ok_or(())
        }
        _ => Err(()),
    }
}

fn parse_color_function<'i>(name: &str, input: &mut Parser<'i>) -> Result<Color, ()> {
    let color = match name {
        "rgb" | "rgba" => parse_rgb_body(input)?,
        "hsl" | "hsla" => parse_hsl_body(input)?,
        "hwb" => parse_hwb_body(input)?,
        "oklab" => parse_oklab_body(input)?,
        "oklch" => parse_oklch_body(input)?,
        "color" => parse_color_fn_body(input)?,
        "color-mix" => parse_color_mix_body(input)?,
        _ => return Err(()),
    };
    input.expect_exhausted().map_err(|_| ())?;
    Ok(color)
}

/// A CSS `<color>` with nothing it says cut away: its red, green and blue in
/// linear-light sRGB, unclamped, so a colour sRGB cannot hold keeps what it
/// is, and its alpha. This is what a color input reads its value as (HTML
/// §4.10.5.1.14), since its `display-p3` mode keeps colours sRGB clips. The
/// components are `f64` so a colour read back from what it serialized to
/// lands where it was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WideColor {
    pub linear_srgb: [f64; 3],
    pub alpha: f32,
}

impl WideColor {
    /// A colour from gamma-encoded sRGB components.
    pub fn from_srgb(rgb: [f64; 3], alpha: f32) -> Self {
        Self {
            linear_srgb: rgb.map(srgb_decode_f64),
            alpha,
        }
    }

    /// A colour from gamma-encoded `display-p3` components.
    pub fn from_display_p3(rgb: [f64; 3], alpha: f32) -> Self {
        let xyz = mul3(&LINEAR_P3_TO_XYZ, rgb.map(srgb_decode_f64));
        Self {
            linear_srgb: mul3(&XYZ_TO_LINEAR_SRGB, xyz),
            alpha,
        }
    }

    /// Its gamma-encoded sRGB components, unclamped.
    pub fn srgb(self) -> [f64; 3] {
        self.linear_srgb.map(srgb_encode_f64)
    }

    /// Its gamma-encoded `display-p3` components, unclamped.
    pub fn display_p3(self) -> [f64; 3] {
        mul3(&XYZ_TO_LINEAR_P3, mul3(&LINEAR_SRGB_TO_XYZ, self.linear_srgb)).map(srgb_encode_f64)
    }
}

/// Parse `text` as one CSS `<color>`, or `None` when it is no colour. A
/// keyword the cascade resolves against an element, `currentcolor`, is none.
pub fn parse_wide_color(text: &str) -> Option<WideColor> {
    let mut input = Parser::new(text);
    let wide = input
        .try_parse(|input| {
            let name = input.expect_function().map_err(|_| ())?.as_ref().to_ascii_lowercase();
            input
                .parse_nested_block(|inner| {
                    let wide = match name.as_str() {
                        "color" => wide_color_function(inner),
                        _ => Err(()),
                    };
                    let wide = wide.and_then(|wide| inner.expect_exhausted().map(|()| wide).map_err(|_| ()));
                    wide.map_err(|()| ParseError::custom(()))
                })
                .map_err(|_: ParseError<()>| ())
        })
        .or_else(|()| {
            parse_color(&mut input).map(|color| {
                WideColor::from_srgb([f64::from(color.r), f64::from(color.g), f64::from(color.b)], color.a)
            })
        })
        .ok()?;
    input.expect_exhausted().ok()?;
    Some(wide)
}

/// `color(<space> <c1> <c2> <c3> [ / <alpha> ]?)` in the spaces whose
/// colours can lie outside sRGB and a color input can keep.
fn wide_color_function<'i>(input: &mut Parser<'i>) -> Result<WideColor, ()> {
    let space = input.expect_ident().map_err(|_| ())?.as_ref().to_ascii_lowercase();
    let mut channel = || parse_unit_pct_or_num(input).map(|value| f64::from(value.unwrap_or(0.0)));
    let rgb = [channel()?, channel()?, channel()?];
    let alpha = parse_slash_alpha(input)?;
    Ok(match space.as_str() {
        "srgb" => WideColor::from_srgb(rgb, alpha),
        "srgb-linear" => WideColor {
            linear_srgb: rgb,
            alpha,
        },
        "display-p3" => WideColor::from_display_p3(rgb, alpha),
        "xyz" | "xyz-d65" => WideColor {
            linear_srgb: mul3(&XYZ_TO_LINEAR_SRGB, rgb),
            alpha,
        },
        "xyz-d50" => WideColor {
            linear_srgb: mul3(&XYZ_TO_LINEAR_SRGB, mul3(&D50_TO_D65, rgb)),
            alpha,
        },
        _ => return Err(()),
    })
}

type Matrix3 = [[f64; 3]; 3];

// The conversion matrices of CSS Color 4 §18, as the exact ratios it gives.
const LINEAR_SRGB_TO_XYZ: Matrix3 = [
    [506752.0 / 1228815.0, 87881.0 / 245763.0, 12673.0 / 70218.0],
    [87098.0 / 409605.0, 175762.0 / 245763.0, 12673.0 / 175545.0],
    [7918.0 / 409605.0, 87881.0 / 737289.0, 1001167.0 / 1053270.0],
];
const XYZ_TO_LINEAR_SRGB: Matrix3 = [
    [12831.0 / 3959.0, -329.0 / 214.0, -1974.0 / 3959.0],
    [-851781.0 / 878810.0, 1648619.0 / 878810.0, 36519.0 / 878810.0],
    [705.0 / 12673.0, -2585.0 / 12673.0, 705.0 / 667.0],
];
const LINEAR_P3_TO_XYZ: Matrix3 = [
    [608311.0 / 1250200.0, 189793.0 / 714400.0, 198249.0 / 1000160.0],
    [35783.0 / 156275.0, 247089.0 / 357200.0, 198249.0 / 2500400.0],
    [0.0, 32229.0 / 714400.0, 5220557.0 / 5000800.0],
];
const XYZ_TO_LINEAR_P3: Matrix3 = [
    [446124.0 / 178915.0, -333277.0 / 357830.0, -72051.0 / 178915.0],
    [-14852.0 / 17905.0, 63121.0 / 35810.0, 423.0 / 17905.0],
    [11844.0 / 330415.0, -50337.0 / 660830.0, 316169.0 / 330415.0],
];
const D50_TO_D65: Matrix3 = [
    [0.955473421488075, -0.02309845494876471, 0.06325924320057072],
    [-0.0283697093338637, 1.0099953980813041, 0.021041441191917323],
    [0.012314014864481998, -0.020507649298898964, 1.330365926242124],
];

fn mul3(matrix: &Matrix3, v: [f64; 3]) -> [f64; 3] {
    matrix.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
}

/// The sRGB transfer function, which `display-p3` shares, extended to
/// negative components by symmetry as CSS Color 4 does.
fn srgb_decode_f64(v: f64) -> f64 {
    if v.abs() <= 0.04045 {
        v / 12.92
    } else {
        v.signum() * ((v.abs() + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb_encode_f64(v: f64) -> f64 {
    if v.abs() <= 0.0031308 {
        12.92 * v
    } else {
        v.signum() * (1.055 * v.abs().powf(1.0 / 2.4) - 0.055)
    }
}

/// `currentcolor | <color>`.
pub(crate) fn parse_color_or_current<'i>(input: &mut Parser<'i>) -> Result<ColorOrCurrent, ()> {
    if input.try_parse(|i| i.expect_ident_matching("currentcolor")).is_ok() {
        return Ok(ColorOrCurrent::CurrentColor);
    }
    parse_color(input).map(ColorOrCurrent::Color)
}

/// `none | currentcolor | <color>`.
pub(crate) fn parse_svg_paint<'i>(input: &mut Parser<'i>) -> Result<SvgPaint, ()> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(SvgPaint::None);
    }
    if input.try_parse(|i| i.expect_ident_matching("currentcolor")).is_ok() {
        return Ok(SvgPaint::CurrentColor);
    }
    parse_color(input).map(SvgPaint::Color)
}

/// `rgb()` / `rgba()` in both legacy comma-separated and CSS Color 4 space-separated forms.
fn parse_rgb_body<'i>(input: &mut Parser<'i>) -> Result<Color, ()> {
    if let Ok(color) = input.try_parse(parse_rgb_legacy) {
        return Ok(color);
    }
    let r = parse_rgb_space_channel(input)?;
    let g = parse_rgb_space_channel(input)?;
    let b = parse_rgb_space_channel(input)?;
    let a = parse_slash_alpha(input)?;
    Ok(Color {
        r: r.clamp(0.0, 1.0),
        g: g.clamp(0.0, 1.0),
        b: b.clamp(0.0, 1.0),
        a,
    })
}

fn parse_rgb_legacy<'i>(input: &mut Parser<'i>) -> Result<Color, ()> {
    let (r, g, b) = if let Ok(r) = input.try_parse(|i| i.expect_percentage()) {
        input.expect_comma().map_err(|_| ())?;
        let g = input.expect_percentage().map_err(|_| ())?;
        input.expect_comma().map_err(|_| ())?;
        let b = input.expect_percentage().map_err(|_| ())?;
        (r, g, b)
    } else {
        let r = expect_finite_number(input)?;
        input.expect_comma().map_err(|_| ())?;
        let g = expect_finite_number(input)?;
        input.expect_comma().map_err(|_| ())?;
        let b = expect_finite_number(input)?;
        (r / 255.0, g / 255.0, b / 255.0)
    };
    let a = if input.try_parse(|i| i.expect_comma()).is_ok() {
        parse_alpha_value(input)?
    } else {
        1.0
    };
    Ok(Color {
        r: r.clamp(0.0, 1.0),
        g: g.clamp(0.0, 1.0),
        b: b.clamp(0.0, 1.0),
        a,
    })
}

fn parse_rgb_space_channel<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    if parse_none(input) {
        return Ok(0.0);
    }
    if let Ok(pct) = input.try_parse(|i| i.expect_percentage()) {
        return pct.is_finite().then_some(pct).ok_or(());
    }
    expect_finite_number(input).map(|v| v / 255.0)
}

/// `hsl()` / `hsla()` in comma-separated and modern space-separated forms.
fn parse_hsl_body<'i>(input: &mut Parser<'i>) -> Result<Color, ()> {
    if let Ok(color) = input.try_parse(parse_hsl_legacy) {
        return Ok(color);
    }
    let h = parse_hue(input)?.unwrap_or(0.0);
    let s = parse_pct_or_num_100(input)?.unwrap_or(0.0).max(0.0);
    let l = parse_pct_or_num_100(input)?.unwrap_or(0.0);
    let a = parse_slash_alpha(input)?;
    let (r, g, b) = hsl_to_rgb(h, s, l);
    Ok(Color {
        r: r.clamp(0.0, 1.0),
        g: g.clamp(0.0, 1.0),
        b: b.clamp(0.0, 1.0),
        a,
    })
}

fn parse_hsl_legacy<'i>(input: &mut Parser<'i>) -> Result<Color, ()> {
    let h = parse_hue_non_none(input)?;
    input.expect_comma().map_err(|_| ())?;
    let s = input.expect_percentage().map_err(|_| ())?.max(0.0);
    input.expect_comma().map_err(|_| ())?;
    let l = input.expect_percentage().map_err(|_| ())?;
    let a = if input.try_parse(|i| i.expect_comma()).is_ok() {
        parse_alpha_value(input)?
    } else {
        1.0
    };
    let (r, g, b) = hsl_to_rgb(h, s, l);
    Ok(Color {
        r: r.clamp(0.0, 1.0),
        g: g.clamp(0.0, 1.0),
        b: b.clamp(0.0, 1.0),
        a,
    })
}

/// `hwb(<hue> <whiteness> <blackness> [ / <alpha> ]?)`.
fn parse_hwb_body<'i>(input: &mut Parser<'i>) -> Result<Color, ()> {
    let h = parse_hue(input)?.unwrap_or(0.0);
    let w = parse_pct_or_num_100(input)?.unwrap_or(0.0);
    let b = parse_pct_or_num_100(input)?.unwrap_or(0.0);
    let a = parse_slash_alpha(input)?;
    let (r, g, bl) = hwb_to_rgb(h, w, b);
    Ok(Color {
        r: r.clamp(0.0, 1.0),
        g: g.clamp(0.0, 1.0),
        b: bl.clamp(0.0, 1.0),
        a,
    })
}

/// `oklab(<L> <a> <b> [ / <alpha> ]?)`.
fn parse_oklab_body<'i>(input: &mut Parser<'i>) -> Result<Color, ()> {
    let l = parse_unit_pct_or_num(input)?.unwrap_or(0.0).clamp(0.0, 1.0);
    let a_ch = parse_scaled_pct_or_num(input, 0.4)?.unwrap_or(0.0);
    let b_ch = parse_scaled_pct_or_num(input, 0.4)?.unwrap_or(0.0);
    let alpha = parse_slash_alpha(input)?;
    let (r, g, b) = oklab_to_srgb(l, a_ch, b_ch);
    Ok(Color { r, g, b, a: alpha })
}

/// `oklch(<L> <C> <H> [ / <alpha> ]?)`.
fn parse_oklch_body<'i>(input: &mut Parser<'i>) -> Result<Color, ()> {
    let l = parse_unit_pct_or_num(input)?.unwrap_or(0.0).clamp(0.0, 1.0);
    let c = parse_scaled_pct_or_num(input, 0.4)?.unwrap_or(0.0).max(0.0);
    let h = parse_hue(input)?.unwrap_or(0.0);
    let alpha = parse_slash_alpha(input)?;
    let rad = h.to_radians();
    let (r, g, b) = oklab_to_srgb(l, c * rad.cos(), c * rad.sin());
    Ok(Color { r, g, b, a: alpha })
}

/// `color(<predefined-space> <c1> <c2> <c3> [ / <alpha> ]?)`.
fn parse_color_fn_body<'i>(input: &mut Parser<'i>) -> Result<Color, ()> {
    let space = input.expect_ident().map_err(|_| ())?.as_ref().to_ascii_lowercase();
    let c1 = parse_unit_pct_or_num(input)?.unwrap_or(0.0);
    let c2 = parse_unit_pct_or_num(input)?.unwrap_or(0.0);
    let c3 = parse_unit_pct_or_num(input)?.unwrap_or(0.0);
    let a = parse_slash_alpha(input)?;
    let (r, g, b) = match space.as_str() {
        "srgb" => (c1.clamp(0.0, 1.0), c2.clamp(0.0, 1.0), c3.clamp(0.0, 1.0)),
        "srgb-linear" => (
            linear_to_srgb(c1).clamp(0.0, 1.0),
            linear_to_srgb(c2).clamp(0.0, 1.0),
            linear_to_srgb(c3).clamp(0.0, 1.0),
        ),
        "display-p3" => linear_rgb_gamut_to_srgb(linear_p3_to_linear_srgb(
            srgb_to_linear(c1),
            srgb_to_linear(c2),
            srgb_to_linear(c3),
        )),
        "xyz" | "xyz-d65" => linear_rgb_gamut_to_srgb(xyz_d65_to_linear_srgb(c1, c2, c3)),
        "xyz-d50" => {
            let (x65, y65, z65) = xyz_d50_to_d65(c1, c2, c3);
            linear_rgb_gamut_to_srgb(xyz_d65_to_linear_srgb(x65, y65, z65))
        }
        _ => return Err(()),
    };
    Ok(Color { r, g, b, a })
}

/// `in <rectangular-space> | in <polar-space> [<hue-interpolation-method>]?`
pub(crate) fn parse_color_interpolation_method<'i>(
    input: &mut Parser<'i>,
) -> Result<(GradientColorSpace, HueInterpolation), ()> {
    input.expect_ident_matching("in").map_err(|_| ())?;
    let space_ident = input.expect_ident().map_err(|_| ())?.as_ref().to_ascii_lowercase();
    let (space, polar) = match space_ident.as_str() {
        "srgb" => (GradientColorSpace::Srgb, false),
        "srgb-linear" => (GradientColorSpace::SrgbLinear, false),
        "oklab" => (GradientColorSpace::Oklab, false),
        "oklch" => (GradientColorSpace::Oklch, true),
        "hsl" => (GradientColorSpace::Hsl, true),
        "hwb" => (GradientColorSpace::Hwb, true),
        _ => return Err(()),
    };
    if !polar {
        return Ok((space, HueInterpolation::Shorter));
    }
    let hue = if let Some(method) = input.try_parse(parse_hue_method_keyword).ok().flatten() {
        input.expect_ident_matching("hue").map_err(|_| ())?;
        method
    } else {
        HueInterpolation::Shorter
    };
    Ok((space, hue))
}

fn parse_hue_method_keyword<'i>(input: &mut Parser<'i>) -> Result<Option<HueInterpolation>, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    if ident.eq_ignore_ascii_case("shorter") {
        Ok(Some(HueInterpolation::Shorter))
    } else if ident.eq_ignore_ascii_case("longer") {
        Ok(Some(HueInterpolation::Longer))
    } else if ident.eq_ignore_ascii_case("increasing") {
        Ok(Some(HueInterpolation::Increasing))
    } else if ident.eq_ignore_ascii_case("decreasing") {
        Ok(Some(HueInterpolation::Decreasing))
    } else {
        Err(())
    }
}

/// `color-mix(in <method>, <color-and-percentage>, <color-and-percentage>)`.
fn parse_color_mix_body<'i>(input: &mut Parser<'i>) -> Result<Color, ()> {
    let (space, hue_method) = parse_color_interpolation_method(input)?;
    input.expect_comma().map_err(|_| ())?;
    let (c1, p1) = parse_color_mix_item(input)?;
    input.expect_comma().map_err(|_| ())?;
    let (c2, p2) = parse_color_mix_item(input)?;
    mix_colors(space, hue_method, c1, p1, c2, p2)
}

fn parse_color_mix_item<'i>(input: &mut Parser<'i>) -> Result<(Color, Option<f32>), ()> {
    if let Ok(pct) = input.try_parse(expect_mix_percentage) {
        let color = parse_color(input)?;
        return Ok((color, Some(pct)));
    }
    let color = parse_color(input)?;
    let pct = input.try_parse(expect_mix_percentage).ok();
    Ok((color, pct))
}

fn expect_mix_percentage<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    let p = input.expect_percentage().map_err(|_| ())?;
    (p.is_finite() && (0.0..=1.0).contains(&p)).then_some(p).ok_or(())
}

fn mix_colors(
    space: GradientColorSpace,
    hue_method: HueInterpolation,
    c1: Color,
    p1: Option<f32>,
    c2: Color,
    p2: Option<f32>,
) -> Result<Color, ()> {
    let (w1, w2) = match (p1, p2) {
        (None, None) => (0.5, 0.5),
        (Some(w1), None) => (w1, 1.0 - w1),
        (None, Some(w2)) => (1.0 - w2, w2),
        (Some(w1), Some(w2)) => (w1, w2),
    };
    let sum = w1 + w2;
    if sum <= 0.0 || !sum.is_finite() {
        return Err(());
    }
    let alpha_multiplier = if sum < 1.0 { sum } else { 1.0 };
    let t = w2 / sum;
    let a1 = c1.a.clamp(0.0, 1.0);
    let a2 = c2.a.clamp(0.0, 1.0);
    let a_interp = a1 * (1.0 - t) + a2 * t;
    let out_alpha = (a_interp * alpha_multiplier).clamp(0.0, 1.0);

    let interp_channel = |v1: f32, v2: f32| -> f32 {
        if a_interp > 0.0 {
            (v1 * a1 * (1.0 - t) + v2 * a2 * t) / a_interp
        } else {
            v1 * (1.0 - t) + v2 * t
        }
    };

    let (r, g, b) = match space {
        GradientColorSpace::Srgb => (
            interp_channel(c1.r, c2.r).clamp(0.0, 1.0),
            interp_channel(c1.g, c2.g).clamp(0.0, 1.0),
            interp_channel(c1.b, c2.b).clamp(0.0, 1.0),
        ),
        GradientColorSpace::SrgbLinear => {
            let lr = interp_channel(srgb_to_linear(c1.r), srgb_to_linear(c2.r));
            let lg = interp_channel(srgb_to_linear(c1.g), srgb_to_linear(c2.g));
            let lb = interp_channel(srgb_to_linear(c1.b), srgb_to_linear(c2.b));
            (
                linear_to_srgb(lr).clamp(0.0, 1.0),
                linear_to_srgb(lg).clamp(0.0, 1.0),
                linear_to_srgb(lb).clamp(0.0, 1.0),
            )
        }
        GradientColorSpace::Oklab => {
            let (l1, a1_ok, b1_ok) = srgb_to_oklab(c1.r, c1.g, c1.b);
            let (l2, a2_ok, b2_ok) = srgb_to_oklab(c2.r, c2.g, c2.b);
            oklab_to_srgb(
                interp_channel(l1, l2),
                interp_channel(a1_ok, a2_ok),
                interp_channel(b1_ok, b2_ok),
            )
        }
        GradientColorSpace::Oklch => {
            let (l1, ch1, h1) = srgb_to_oklch(c1.r, c1.g, c1.b);
            let (l2, ch2, h2) = srgb_to_oklch(c2.r, c2.g, c2.b);
            let l = interp_channel(l1, l2);
            let c = interp_channel(ch1, ch2).max(0.0);
            let h = interpolate_hue(h1, h2, t, hue_method).to_radians();
            oklab_to_srgb(l, c * h.cos(), c * h.sin())
        }
        GradientColorSpace::Hsl => {
            let (h1, s1, l1) = rgb_to_hsl(c1.r, c1.g, c1.b);
            let (h2, s2, l2) = rgb_to_hsl(c2.r, c2.g, c2.b);
            let h = interpolate_hue(h1, h2, t, hue_method);
            let s = interp_channel(s1, s2).max(0.0);
            let l = interp_channel(l1, l2);
            let (r, g, b) = hsl_to_rgb(h, s, l);
            (r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0))
        }
        GradientColorSpace::Hwb => {
            let (h1, w1, b1) = rgb_to_hwb(c1.r, c1.g, c1.b);
            let (h2, w2, b2) = rgb_to_hwb(c2.r, c2.g, c2.b);
            let h = interpolate_hue(h1, h2, t, hue_method);
            let w = interp_channel(w1, w2);
            let bl = interp_channel(b1, b2);
            let (r, g, b) = hwb_to_rgb(h, w, bl);
            (r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0))
        }
    };
    Ok(Color { r, g, b, a: out_alpha })
}

fn interpolate_hue(h1: Option<f32>, h2: Option<f32>, t: f32, method: HueInterpolation) -> f32 {
    let (Some(mut a), Some(mut b)) = (h1, h2) else {
        return h1.or(h2).unwrap_or(0.0);
    };
    a = a.rem_euclid(360.0);
    b = b.rem_euclid(360.0);
    match method {
        HueInterpolation::Shorter => {
            let diff = b - a;
            if diff > 180.0 {
                a += 360.0;
            } else if diff < -180.0 {
                b += 360.0;
            }
        }
        HueInterpolation::Longer => {
            let diff = b - a;
            if 0.0 < diff && diff < 180.0 {
                a += 360.0;
            } else if -180.0 < diff && diff <= 0.0 {
                b += 360.0;
            }
        }
        HueInterpolation::Increasing => {
            if b < a {
                b += 360.0;
            }
        }
        HueInterpolation::Decreasing => {
            if a < b {
                a += 360.0;
            }
        }
    }
    (a * (1.0 - t) + b * t).rem_euclid(360.0)
}

// ---------------------------------------------------------------------------
// Component helpers
// ---------------------------------------------------------------------------

fn parse_none<'i>(input: &mut Parser<'i>) -> bool {
    input.try_parse(|i| i.expect_ident_matching("none")).is_ok()
}

fn expect_finite_number<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    let value = input.expect_number().map_err(|_| ())?;
    value.is_finite().then_some(value).ok_or(())
}

fn parse_slash_alpha<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    if input.try_parse(|i| i.expect_delim('/').map(|_| ())).is_err() {
        return Ok(1.0);
    }
    if parse_none(input) {
        return Ok(0.0);
    }
    parse_alpha_value(input)
}

fn parse_alpha_value<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    let raw = input
        .try_parse(|i| i.expect_percentage())
        .or_else(|_| input.expect_number())
        .map_err(|_| ())?;
    if !raw.is_finite() {
        return Err(());
    }
    Ok(raw.clamp(0.0, 1.0))
}

fn parse_hue<'i>(input: &mut Parser<'i>) -> Result<Option<f32>, ()> {
    if parse_none(input) {
        return Ok(None);
    }
    parse_hue_non_none(input).map(Some)
}

fn parse_hue_non_none<'i>(input: &mut Parser<'i>) -> Result<f32, ()> {
    if let Ok(angle) = input.try_parse(crate::dimension::angle) {
        return Ok(angle.degrees().rem_euclid(360.0));
    }
    expect_finite_number(input).map(|deg| deg.rem_euclid(360.0))
}

fn parse_pct_or_num_100<'i>(input: &mut Parser<'i>) -> Result<Option<f32>, ()> {
    if parse_none(input) {
        return Ok(None);
    }
    if let Ok(pct) = input.try_parse(|i| i.expect_percentage()) {
        return pct.is_finite().then_some(Some(pct)).ok_or(());
    }
    expect_finite_number(input).map(|v| Some(v / 100.0))
}

fn parse_unit_pct_or_num<'i>(input: &mut Parser<'i>) -> Result<Option<f32>, ()> {
    parse_scaled_pct_or_num(input, 1.0)
}

fn parse_scaled_pct_or_num<'i>(input: &mut Parser<'i>, pct_scale: f32) -> Result<Option<f32>, ()> {
    if parse_none(input) {
        return Ok(None);
    }
    if let Ok(pct) = input.try_parse(|i| i.expect_percentage()) {
        return pct.is_finite().then_some(Some(pct * pct_scale)).ok_or(());
    }
    expect_finite_number(input).map(Some)
}

// ---------------------------------------------------------------------------
// Colour-space conversions
// ---------------------------------------------------------------------------

/// Convert HSL (`h` in degrees, `s` & `l` in `0.0..=1.0`) to `(r, g, b)`.
pub(crate) fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    let h = h.rem_euclid(360.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;

    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    (r1 + m, g1 + m, b1 + m)
}

fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (Option<f32>, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let l = 0.5 * (max + min);
    if d <= 1e-6 {
        return (None, 0.0, l);
    }
    let s = if l == 0.0 || l == 1.0 {
        0.0
    } else {
        (max - l) / l.min(1.0 - l)
    };
    let mut h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h *= 60.0;
    (Some(h.rem_euclid(360.0)), s, l)
}

fn hwb_to_rgb(h: f32, w: f32, b: f32) -> (f32, f32, f32) {
    if w + b >= 1.0 {
        let gray = w / (w + b);
        return (gray, gray, gray);
    }
    let (r, g, bl) = hsl_to_rgb(h, 1.0, 0.5);
    let scale = 1.0 - w - b;
    (r * scale + w, g * scale + w, bl * scale + w)
}

fn rgb_to_hwb(r: f32, g: f32, b: f32) -> (Option<f32>, f32, f32) {
    let (h, _, _) = rgb_to_hsl(r, g, b);
    let w = r.min(g).min(b);
    let bl = 1.0 - r.max(g).max(b);
    (h, w, bl)
}

fn srgb_to_linear(v: f32) -> f32 {
    if v.abs() <= 0.04045 {
        v / 12.92
    } else {
        v.signum() * ((v.abs() + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(v: f32) -> f32 {
    if v.abs() <= 0.0031308 {
        12.92 * v
    } else {
        v.signum() * (1.055 * v.abs().powf(1.0 / 2.4) - 0.055)
    }
}

fn srgb_to_oklab(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    linear_srgb_to_oklab(srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b))
}

fn linear_srgb_to_oklab(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    (
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    )
}

fn oklab_to_linear_srgb(l: f32, a: f32, b: f32) -> (f32, f32, f32) {
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let lc = l_ * l_ * l_;
    let mc = m_ * m_ * m_;
    let sc = s_ * s_ * s_;
    (
        4.076_741_7 * lc - 3.307_711_6 * mc + 0.230_969_94 * sc,
        -1.268_438 * lc + 2.609_757_4 * mc - 0.341_319_4 * sc,
        -0.004_196_086 * lc - 0.703_418_6 * mc + 1.707_614_7 * sc,
    )
}

fn in_unit_gamut((r, g, b): (f32, f32, f32)) -> bool {
    (0.0..=1.0).contains(&r) && (0.0..=1.0).contains(&g) && (0.0..=1.0).contains(&b)
}

fn clip_linear_srgb((r, g, b): (f32, f32, f32)) -> (f32, f32, f32) {
    (r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0))
}

fn delta_e_ok(a: (f32, f32, f32), b: (f32, f32, f32)) -> f32 {
    let dl = a.0 - b.0;
    let da = a.1 - b.1;
    let db = a.2 - b.2;
    (dl * dl + da * da + db * db).sqrt()
}

fn oklab_to_srgb(l: f32, a: f32, b: f32) -> (f32, f32, f32) {
    let lin = oklab_to_linear_srgb(l, a, b);
    if in_unit_gamut(lin) {
        return (
            linear_to_srgb(lin.0).clamp(0.0, 1.0),
            linear_to_srgb(lin.1).clamp(0.0, 1.0),
            linear_to_srgb(lin.2).clamp(0.0, 1.0),
        );
    }
    if l <= 0.0 {
        return (0.0, 0.0, 0.0);
    }
    if l >= 1.0 {
        return (1.0, 1.0, 1.0);
    }
    const JND: f32 = 0.02;
    let clipped = clip_linear_srgb(lin);
    if delta_e_ok((l, a, b), linear_srgb_to_oklab(clipped.0, clipped.1, clipped.2)) < JND {
        return (
            linear_to_srgb(clipped.0).clamp(0.0, 1.0),
            linear_to_srgb(clipped.1).clamp(0.0, 1.0),
            linear_to_srgb(clipped.2).clamp(0.0, 1.0),
        );
    }
    // Gamut-map into sRGB along constant lightness & hue using CSS Color 4 MINDE.
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    while hi - lo > 1e-4 {
        let mid = 0.5 * (lo + hi);
        let cand = oklab_to_linear_srgb(l, a * mid, b * mid);
        if in_unit_gamut(cand) {
            lo = mid;
        } else {
            let clip_cand = clip_linear_srgb(cand);
            if delta_e_ok(
                (l, a * mid, b * mid),
                linear_srgb_to_oklab(clip_cand.0, clip_cand.1, clip_cand.2),
            ) < JND
            {
                lo = mid;
            } else {
                hi = mid;
            }
        }
    }
    let mapped = clip_linear_srgb(oklab_to_linear_srgb(l, a * lo, b * lo));
    (
        linear_to_srgb(mapped.0).clamp(0.0, 1.0),
        linear_to_srgb(mapped.1).clamp(0.0, 1.0),
        linear_to_srgb(mapped.2).clamp(0.0, 1.0),
    )
}

fn linear_rgb_gamut_to_srgb((r, g, b): (f32, f32, f32)) -> (f32, f32, f32) {
    if in_unit_gamut((r, g, b)) {
        return (
            linear_to_srgb(r).clamp(0.0, 1.0),
            linear_to_srgb(g).clamp(0.0, 1.0),
            linear_to_srgb(b).clamp(0.0, 1.0),
        );
    }
    let (l, a, bk) = linear_srgb_to_oklab(r, g, b);
    oklab_to_srgb(l, a, bk)
}

fn srgb_to_oklch(r: f32, g: f32, b: f32) -> (f32, f32, Option<f32>) {
    let (l, a, bk) = srgb_to_oklab(r, g, b);
    let c = a.hypot(bk);
    if c <= 1e-4 {
        (l, 0.0, None)
    } else {
        (l, c, Some(bk.atan2(a).to_degrees().rem_euclid(360.0)))
    }
}

fn linear_p3_to_linear_srgb(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let x = 0.486_570_95 * r + 0.265_667_7 * g + 0.198_217_28 * b;
    let y = 0.228_974_57 * r + 0.691_738_55 * g + 0.079_286_91 * b;
    let z = 0.045_113_38 * g + 1.043_944_4 * b;
    xyz_d65_to_linear_srgb(x, y, z)
}

fn xyz_d65_to_linear_srgb(x: f32, y: f32, z: f32) -> (f32, f32, f32) {
    (
        3.240_97 * x - 1.537_383_2 * y - 0.498_610_76 * z,
        -0.969_243_65 * x + 1.875_967_5 * y + 0.041_555_06 * z,
        0.055_630_08 * x - 0.203_976_96 * y + 1.056_971_5 * z,
    )
}

fn xyz_d50_to_d65(x: f32, y: f32, z: f32) -> (f32, f32, f32) {
    (
        0.955_473_4 * x - 0.023_098_537 * y + 0.063_259_31 * z,
        -0.028_369_707 * x + 1.009_995_5 * y + 0.021_041_4 * z,
        0.012_314_002 * x - 0.020_507_696 * y + 1.330_366 * z,
    )
}

// ---------------------------------------------------------------------------
// `currentcolor` token scanning & substitution
// ---------------------------------------------------------------------------

/// Replace every bare `currentcolor` identifier token in `css` with `replacement`,
/// returning `None` if `css` contained none.
pub(crate) fn substitute_currentcolor(css: &str, replacement: &str) -> Option<String> {
    let mut parser = Parser::new(css);
    let mut spans = Vec::new();
    scan_currentcolor(&mut parser, &mut spans);
    if spans.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(css.len() + spans.len() * replacement.len());
    let mut written = 0;
    for span in spans {
        out.push_str(&css[written..span.start]);
        out.push_str(replacement);
        written = span.end;
    }
    out.push_str(&css[written..]);
    Some(out)
}

/// Format a resolved `Color` using CSS Color 4 `color(srgb r g b / a)` so f32
/// channel precision survives re-parsing cleanly.
pub(crate) fn format_resolved_color(color: Color) -> String {
    format!("color(srgb {} {} {} / {})", color.r, color.g, color.b, color.a)
}

fn scan_currentcolor(input: &mut Parser<'_>, spans: &mut Vec<Range<usize>>) {
    loop {
        let start = input.position().byte_index();
        let Ok(token) = input.next_including_whitespace_and_comments().cloned() else {
            return;
        };
        match token {
            Token::Ident(ref ident) if ident.eq_ignore_ascii_case("currentcolor") => {
                spans.push(start..input.position().byte_index());
            }
            Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => {
                let _ = input.parse_nested_block(|nested| -> Result<(), ParseError<()>> {
                    scan_currentcolor(nested, spans);
                    Ok(())
                });
            }
            _ => {}
        }
    }
}

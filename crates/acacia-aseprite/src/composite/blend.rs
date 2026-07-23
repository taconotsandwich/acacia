use crate::BlendMode;

pub(super) fn multiply_opacity(left: u8, right: u8) -> u8 {
    mul_un8(i32::from(left), i32::from(right)) as u8
}

pub(super) fn blend_pixel(destination: &mut [u8], source: [u8; 4], opacity: u8, mode: BlendMode) {
    let backdrop = [
        destination[0],
        destination[1],
        destination[2],
        destination[3],
    ];
    let output = match mode {
        BlendMode::Normal => blend_normal(backdrop, source, opacity),
        _ => blend_current(backdrop, source, opacity, mode),
    };
    destination[..4].copy_from_slice(&output);
}

fn blend_current(backdrop: [u8; 4], source: [u8; 4], opacity: u8, mode: BlendMode) -> [u8; 4] {
    if backdrop[3] == 0 {
        return blend_normal(backdrop, source, opacity);
    }

    let normal = blend_normal(backdrop, source, opacity);
    let blended = blend_mode_composite(backdrop, source, opacity, mode);
    let normal_to_blend = blend_merge(normal, blended, backdrop[3]);
    let source_alpha = multiply_opacity(source[3], opacity);
    let composite_alpha = multiply_opacity(backdrop[3], source_alpha);
    blend_merge(normal_to_blend, blended, composite_alpha)
}

fn blend_normal(backdrop: [u8; 4], source: [u8; 4], opacity: u8) -> [u8; 4] {
    if backdrop[3] == 0 {
        return [
            source[0],
            source[1],
            source[2],
            multiply_opacity(source[3], opacity),
        ];
    }
    if source[3] == 0 {
        return backdrop;
    }

    let backdrop_alpha = i32::from(backdrop[3]);
    let source_alpha = i32::from(multiply_opacity(source[3], opacity));
    let output_alpha = source_alpha + backdrop_alpha - mul_un8(backdrop_alpha, source_alpha);
    let channel = |backdrop: u8, source: u8| {
        let backdrop = i32::from(backdrop);
        let source = i32::from(source);
        (backdrop + (source - backdrop) * source_alpha / output_alpha) as u8
    };
    [
        channel(backdrop[0], source[0]),
        channel(backdrop[1], source[1]),
        channel(backdrop[2], source[2]),
        output_alpha as u8,
    ]
}

fn blend_merge(backdrop: [u8; 4], source: [u8; 4], opacity: u8) -> [u8; 4] {
    let backdrop_alpha = i32::from(backdrop[3]);
    let source_alpha = i32::from(source[3]);
    let opacity = i32::from(opacity);
    let mut channels: [u8; 3] = if backdrop_alpha == 0 {
        [source[0], source[1], source[2]]
    } else if source_alpha == 0 {
        [backdrop[0], backdrop[1], backdrop[2]]
    } else {
        std::array::from_fn(|index| {
            let backdrop = i32::from(backdrop[index]);
            let source = i32::from(source[index]);
            (backdrop + mul_un8(source - backdrop, opacity)) as u8
        })
    };
    let output_alpha = backdrop_alpha + mul_un8(source_alpha - backdrop_alpha, opacity);
    if output_alpha == 0 {
        channels.fill(0);
    }
    [channels[0], channels[1], channels[2], output_alpha as u8]
}

fn blend_mode_composite(
    backdrop: [u8; 4],
    source: [u8; 4],
    opacity: u8,
    mode: BlendMode,
) -> [u8; 4] {
    let channels = blend_rgb(
        [backdrop[0], backdrop[1], backdrop[2]],
        [source[0], source[1], source[2]],
        mode,
    );
    blend_normal(
        backdrop,
        [channels[0], channels[1], channels[2], source[3]],
        opacity,
    )
}

fn blend_rgb(backdrop: [u8; 3], source: [u8; 3], mode: BlendMode) -> [u8; 3] {
    match mode {
        BlendMode::Normal => source,
        BlendMode::Multiply => map_channels(backdrop, source, |b, s| {
            mul_un8(i32::from(b), i32::from(s)) as u8
        }),
        BlendMode::Screen => map_channels(backdrop, source, |b, s| {
            (i32::from(b) + i32::from(s) - mul_un8(i32::from(b), i32::from(s))) as u8
        }),
        BlendMode::Overlay => map_channels(backdrop, source, |b, s| hard_light(s, b)),
        BlendMode::Darken => map_channels(backdrop, source, u8::min),
        BlendMode::Lighten => map_channels(backdrop, source, u8::max),
        BlendMode::ColorDodge => map_channels(backdrop, source, color_dodge),
        BlendMode::ColorBurn => map_channels(backdrop, source, color_burn),
        BlendMode::HardLight => map_channels(backdrop, source, hard_light),
        BlendMode::SoftLight => map_channels(backdrop, source, soft_light),
        BlendMode::Difference => map_channels(backdrop, source, u8::abs_diff),
        BlendMode::Exclusion => map_channels(backdrop, source, |b, s| {
            (i32::from(b) + i32::from(s) - 2 * mul_un8(i32::from(b), i32::from(s))) as u8
        }),
        BlendMode::Hue => blend_hsl(backdrop, source, HslMode::Hue),
        BlendMode::Saturation => blend_hsl(backdrop, source, HslMode::Saturation),
        BlendMode::Color => blend_hsl(backdrop, source, HslMode::Color),
        BlendMode::Luminosity => blend_hsl(backdrop, source, HslMode::Luminosity),
        BlendMode::Addition => map_channels(backdrop, source, u8::saturating_add),
        BlendMode::Subtract => map_channels(backdrop, source, u8::saturating_sub),
        BlendMode::Divide => map_channels(backdrop, source, divide),
    }
}

fn map_channels(backdrop: [u8; 3], source: [u8; 3], function: impl Fn(u8, u8) -> u8) -> [u8; 3] {
    [
        function(backdrop[0], source[0]),
        function(backdrop[1], source[1]),
        function(backdrop[2], source[2]),
    ]
}

fn hard_light(backdrop: u8, source: u8) -> u8 {
    if source < 128 {
        mul_un8(i32::from(backdrop), i32::from(source) << 1) as u8
    } else {
        let source = (i32::from(source) << 1) - 255;
        (i32::from(backdrop) + source - mul_un8(i32::from(backdrop), source)) as u8
    }
}

fn color_dodge(backdrop: u8, source: u8) -> u8 {
    if backdrop == 0 {
        0
    } else {
        let denominator = 255 - u32::from(source);
        if u32::from(backdrop) >= denominator {
            255
        } else {
            div_un8(u32::from(backdrop), denominator)
        }
    }
}

fn color_burn(backdrop: u8, source: u8) -> u8 {
    if backdrop == 255 {
        255
    } else {
        let numerator = 255 - u32::from(backdrop);
        if numerator >= u32::from(source) {
            0
        } else {
            255 - div_un8(numerator, u32::from(source))
        }
    }
}

fn soft_light(backdrop: u8, source: u8) -> u8 {
    let backdrop = f64::from(backdrop) / 255.0;
    let source = f64::from(source) / 255.0;
    let curve = if backdrop <= 0.25 {
        ((16.0 * backdrop - 12.0) * backdrop + 4.0) * backdrop
    } else {
        backdrop.sqrt()
    };
    let output = if source <= 0.5 {
        backdrop - (1.0 - 2.0 * source) * backdrop * (1.0 - backdrop)
    } else {
        backdrop + (2.0 * source - 1.0) * (curve - backdrop)
    };
    (output * 255.0 + 0.5) as u8
}

fn divide(backdrop: u8, source: u8) -> u8 {
    if backdrop == 0 {
        0
    } else if backdrop >= source {
        255
    } else {
        div_un8(u32::from(backdrop), u32::from(source))
    }
}

#[derive(Clone, Copy)]
enum HslMode {
    Hue,
    Saturation,
    Color,
    Luminosity,
}

fn blend_hsl(backdrop: [u8; 3], source: [u8; 3], mode: HslMode) -> [u8; 3] {
    let backdrop = backdrop.map(|channel| f64::from(channel) / 255.0);
    let source = source.map(|channel| f64::from(channel) / 255.0);
    let output = match mode {
        HslMode::Hue => set_luminosity(
            set_saturation(source, saturation(backdrop)),
            luminosity(backdrop),
        ),
        HslMode::Saturation => set_luminosity(
            set_saturation(backdrop, saturation(source)),
            luminosity(backdrop),
        ),
        HslMode::Color => set_luminosity(source, luminosity(backdrop)),
        HslMode::Luminosity => set_luminosity(backdrop, luminosity(source)),
    };
    output.map(|channel| ((255.0 * channel) as i32).clamp(0, 255) as u8)
}

fn luminosity(color: [f64; 3]) -> f64 {
    0.3 * color[0] + 0.59 * color[1] + 0.11 * color[2]
}

fn saturation(color: [f64; 3]) -> f64 {
    color.iter().copied().fold(f64::NEG_INFINITY, f64::max)
        - color.iter().copied().fold(f64::INFINITY, f64::min)
}

fn set_luminosity(mut color: [f64; 3], target: f64) -> [f64; 3] {
    let delta = target - luminosity(color);
    for channel in &mut color {
        *channel += delta;
    }
    clip_color(color)
}

fn clip_color(mut color: [f64; 3]) -> [f64; 3] {
    let luminosity = luminosity(color);
    let minimum = color.iter().copied().fold(f64::INFINITY, f64::min);
    let maximum = color.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if minimum < 0.0 {
        for channel in &mut color {
            *channel = luminosity + (*channel - luminosity) * luminosity / (luminosity - minimum);
        }
    }
    if maximum > 1.0 {
        for channel in &mut color {
            *channel =
                luminosity + (*channel - luminosity) * (1.0 - luminosity) / (maximum - luminosity);
        }
    }
    color
}

fn set_saturation(mut color: [f64; 3], target: f64) -> [f64; 3] {
    let minimum = color.iter().copied().fold(f64::INFINITY, f64::min);
    let maximum = color.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let range = maximum - minimum;
    if range > 0.0 {
        for channel in &mut color {
            *channel = (*channel - minimum) * target / range;
        }
    } else {
        color.fill(0.0);
    }
    color
}

fn mul_un8(left: i32, right: i32) -> i32 {
    let product = left * right + 128;
    ((product >> 8) + product) >> 8
}

fn div_un8(numerator: u32, denominator: u32) -> u8 {
    ((numerator * 255 + denominator / 2) / denominator) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_alpha_composite_matches_current_integer_pipeline() {
        let mut destination = [0, 0, 255, 255];
        blend_pixel(&mut destination, [255, 0, 0, 128], 255, BlendMode::Normal);
        assert_eq!(destination, [128, 0, 127, 255]);
    }

    #[test]
    fn multiply_matches_current_integer_channel_product() {
        let mut destination = [128, 64, 255, 255];
        blend_pixel(
            &mut destination,
            [128, 128, 128, 255],
            255,
            BlendMode::Multiply,
        );
        assert_eq!(destination, [64, 32, 128, 255]);
    }

    #[test]
    fn nonlinear_blend_modes_match_current_boundary_rules() {
        assert_eq!(
            blend_rgb([0, 255, 0], [255, 0, 0], BlendMode::ColorDodge),
            [0, 255, 0]
        );
        assert_eq!(
            blend_rgb([255, 0, 255], [0, 255, 0], BlendMode::ColorBurn),
            [255, 0, 255]
        );
        assert_eq!(
            blend_rgb([0, 128, 255], [0, 255, 0], BlendMode::Divide),
            [0, 128, 255]
        );
    }

    #[test]
    fn opacity_multiplication_uses_current_rounding() {
        assert_eq!(multiply_opacity(128, 128), 64);
        assert_eq!(multiply_opacity(255, 128), 128);
    }
}

use super::*;
use crate::resource::PackedColorKind;

pub(super) fn clear(color: Color, kind: PackedColorKind) -> Color {
    let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
    let pair = |first, second| f64::from(byte(first) | (byte(second) << 8));
    match kind {
        PackedColorKind::Albedo => Color {
            r: pair(color.r, color.g),
            g: pair(color.b, color.a),
            b: 0.0,
            a: 0.0,
        },
        PackedColorKind::MetallicRoughness => Color {
            r: pair(color.r, color.g),
            g: f64::from(half::f16::from_f64(color.a).to_bits()),
            b: 0.0,
            a: 0.0,
        },
        PackedColorKind::Normal => {
            let half =
                [color.r, color.g, color.b].map(|value| half::f16::from_f64(value).to_bits());
            if half.iter().all(|bits| bits & 0x7fff == 0) {
                return Color::TRANSPARENT;
            }
            // Oct geometry uses 1..65535 in both words. Y=0 is clear-only;
            // X=-0 marks an otherwise zero first component without colliding
            // with the invalid-direction (0,0) sentinel. XYZ stay unnormalized.
            Color {
                r: f64::from(if half[0] == 0 { 0x8000 } else { half[0] }),
                g: 0.0,
                b: f64::from(half[1]),
                a: f64::from(half[2]),
            }
        }
    }
}

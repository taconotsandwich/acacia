/// Parse a value the way the runtime `parse_attr_f32` does: trim, parse as
/// `f32`, and reject non-finite results (`NaN`, `inf`).
pub fn parse_value(text: &str) -> Option<f32> {
    text.trim()
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
}

/// Canonical attribute form: `format!("{value}")`. Byte-identical output is
/// load-bearing for the runtime's change-detection, so this must stay the plain
/// `Display` formatting.
pub fn format_canonical(value: f32) -> String {
    format!("{value}")
}

/// Fixed-decimal display with `precision` places, matching FlatSlider's inline
/// prefill (`value.to-fixed(precision)`).
pub fn format_display(value: f32, precision: usize) -> String {
    format!("{value:.precision$}")
}

#[cfg(test)]
#[path = "tests/format/mod.rs"]
mod tests;

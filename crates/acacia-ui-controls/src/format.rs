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
mod tests {
    use super::*;

    #[test]
    fn parse_trims_whitespace() {
        assert_eq!(parse_value("  1.5  "), Some(1.5));
        assert_eq!(parse_value(" 0 "), Some(0.0));
        assert_eq!(parse_value("\t-3.5\n"), Some(-3.5));
    }

    #[test]
    fn parse_accepts_plain_numbers() {
        assert_eq!(parse_value("42"), Some(42.0));
        assert_eq!(parse_value("1e3"), Some(1000.0));
    }

    #[test]
    fn parse_rejects_empty_and_garbage() {
        assert_eq!(parse_value(""), None);
        assert_eq!(parse_value("   "), None);
        assert_eq!(parse_value("abc"), None);
        assert_eq!(parse_value("1.2.3"), None);
    }

    #[test]
    fn parse_rejects_non_finite() {
        assert_eq!(parse_value("nan"), None);
        assert_eq!(parse_value("NaN"), None);
        assert_eq!(parse_value("inf"), None);
        assert_eq!(parse_value("-inf"), None);
        assert_eq!(parse_value("infinity"), None);
    }

    #[test]
    fn canonical_matches_display_formatting() {
        assert_eq!(format_canonical(1.0), "1");
        assert_eq!(format_canonical(100.0), "100");
        assert_eq!(format_canonical(42.0), "42");
        assert_eq!(format_canonical(0.5), "0.5");
        assert_eq!(format_canonical(0.1), "0.1");
        assert_eq!(format_canonical(-2.5), "-2.5");
        assert_eq!(format_canonical(-0.0), "-0");
    }

    #[test]
    fn display_respects_precision() {
        assert_eq!(format_display(1.5, 1), "1.5");
        assert_eq!(format_display(2.0, 3), "2.000");
        assert_eq!(format_display(3.14159, 2), "3.14");
        assert_eq!(format_display(1.23456, 3), "1.235");
        assert_eq!(format_display(42.0, 0), "42");
    }
}

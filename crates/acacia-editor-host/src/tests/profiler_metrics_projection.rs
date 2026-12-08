use super::*;

#[test]
fn format_gauge_value_renders_whole_numbers_up_to_limit_without_decimals() {
    assert_eq!(format_gauge_value(42.0), "42");
    assert_eq!(format_gauge_value(1_000_000_000.0), "1000000000.00");
    assert_eq!(format_gauge_value(-1_000_000_000.0), "-1000000000.00");
    assert_eq!(format_gauge_value(1.5), "1.50");
}

use super::*;
use crate::computed::ComputedStyle;

#[test]
fn applying_reports_a_change_and_keeps_the_field_storage() {
    let row = descriptor_by_name("background-position").unwrap();
    let mut style = ComputedStyle::default();
    let first = row.parse_value("1px 2px").unwrap();
    assert!(row.apply_changed(&mut style, &first));
    let storage = style.background_position.as_ptr();
    assert!(!row.apply_changed(&mut style, &first));
    let second = row.parse_value("3px 4px").unwrap();
    assert!(row.apply_changed(&mut style, &second));
    assert_eq!(style.background_position.as_ptr(), storage);
    assert_eq!(row.computed_declaration(&style), Some(second));
}

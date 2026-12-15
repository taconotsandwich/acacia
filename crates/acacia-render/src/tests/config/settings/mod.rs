use super::*;
use acacia_binary::{Table, Value};

fn with_count(count: i64) -> Table {
    Table::from_iter([("count".to_string(), Value::Integer(count))])
}

#[test]
fn a_ranged_u32_setting_accepts_both_bounds_and_rejects_what_lies_outside() {
    assert_eq!(setting_u32_in_range(&Table::new(), "count", 4, 2, 8), Ok(4));
    assert_eq!(setting_u32_in_range(&with_count(2), "count", 4, 2, 8), Ok(2));
    assert_eq!(setting_u32_in_range(&with_count(8), "count", 4, 2, 8), Ok(8));
    for outside in [1, 9] {
        assert_eq!(
            setting_u32_in_range(&with_count(outside), "count", 4, 2, 8),
            Err(RenderSettingError::U32OutOfBounds {
                key: "count".to_string(),
                min: 2,
                max: 8,
            }),
            "{outside}"
        );
    }
}

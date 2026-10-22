use super::*;

#[test]
fn us_table_labels_every_key_in_key_order() {
    let names: Vec<&str> = US_LABELS.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, KEY_NAMES);
}

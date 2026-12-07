use super::*;

#[test]
fn us_table_labels_every_key_in_key_order() {
    let names: Vec<&str> = US_LABELS.iter().map(|(name, _)| *name).collect();
    assert_eq!(names, KEY_NAMES);
}

#[test]
fn label_of_prefers_installed_over_us_default() {
    let labels = KeyLabels::new([("KeyQ".to_owned(), "A".to_owned())]);
    assert_eq!(labels.label_of(Key::KeyQ), "A");
    assert_eq!(labels.label_of(Key::KeyW), "W");
    assert_eq!(labels.label("KeyQ"), Some("A"));
    assert_eq!(labels.label("KeyW"), Some("W"));
    assert_eq!(labels.label("NotAKey"), None);
}

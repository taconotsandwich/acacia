use super::*;

#[test]
fn set_labels_are_distinct() {
    let labels = [
        NATIVE_SCRIPTS_UPDATE_SET,
        NATIVE_SCRIPTS_FIXED_UPDATE_SET,
        NATIVE_SCRIPTS_LATE_UPDATE_SET,
        NATIVE_SCRIPTS_DECLARED_UPDATE_SET,
        NATIVE_SCRIPTS_DECLARED_FIXED_SET,
        NATIVE_SCRIPTS_DECLARED_LATE_SET,
    ];
    for (index, label) in labels.iter().enumerate() {
        assert!(!label.is_empty(), "the empty label is the unnamed set");
        for other in &labels[index + 1..] {
            assert_ne!(label, other, "set labels must be distinct");
        }
    }
}

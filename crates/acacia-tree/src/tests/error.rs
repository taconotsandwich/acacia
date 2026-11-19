use super::TreeError;
use alloc::string::ToString;

#[test]
fn paths_join_like_the_managed_exception() {
    let error = TreeError::new("unknown key.")
        .at("[1]", false)
        .at("all", true);
    assert_eq!(error.path(), "all[1]");
    let nested = TreeError::at_path("next", "bad.").at("first", true);
    assert_eq!(nested.to_string(), "first.next: bad.");
    assert_eq!(TreeError::new("whole.").to_string(), "whole.");
}

#[test]
fn a_field_segment_ends_the_unknown_name_mark() {
    let element = TreeError::unknown_enum_name("x").at("[0]", false);
    assert!(element.is_unknown_enum_name());
    assert!(!element.at("list", true).is_unknown_enum_name());
}

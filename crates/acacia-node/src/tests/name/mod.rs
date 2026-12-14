use super::*;

#[test]
fn from_imported_enforces_max_bytes_without_truncating_exact_limit() {
    let exact = "a".repeat(MAX_BYTES);
    let converted = from_imported(&exact);
    assert_eq!(converted.len(), MAX_BYTES);
    assert_eq!(converted, exact);
    assert_eq!(validate(&converted), Ok(()));

    let over_ascii = "a".repeat(MAX_BYTES + 5);
    let truncated_ascii = from_imported(&over_ascii);
    assert_eq!(truncated_ascii.len(), MAX_BYTES);
    assert_eq!(validate(&truncated_ascii), Ok(()));

    let mut boundary_utf8 = "a".repeat(MAX_BYTES - 1);
    boundary_utf8.push('\u{00e9}');
    let truncated_utf8 = from_imported(&boundary_utf8);
    assert_eq!(truncated_utf8.len(), MAX_BYTES - 1);
    assert_eq!(validate(&truncated_utf8), Ok(()));
}

#[test]
fn from_imported_sanitizes_reserved_control_and_dot_names() {
    assert_eq!(from_imported("a/b:c\n"), "a_b_c_");
    assert_eq!(from_imported("."), "_");
    assert_eq!(from_imported(".."), "_");
}

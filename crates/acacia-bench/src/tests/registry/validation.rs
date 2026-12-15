use super::*;

#[test]
fn validate_id_requires_lowercase_or_digit_start_and_allowed_characters() {
    for valid in ["a", "0", "bench-1_2.case"] {
        validate_id("target", valid).unwrap();
    }
    for invalid in ["", "-bad", "_bad", ".bad", "Bad", "aB", "a!", "a/b", "a b"] {
        let error = validate_id("target", invalid).unwrap_err();
        assert!(matches!(
            &error,
            RegistryError::InvalidId { kind, value } if kind == "target" && value == invalid
        ));
        assert_eq!(error.to_string(), format!("invalid benchmark target id '{invalid}'"));
    }
}

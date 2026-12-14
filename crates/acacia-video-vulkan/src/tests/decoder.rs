use super::nonzero_or;

#[test]
fn nonzero_or_returns_fallback_only_when_value_is_zero() {
    assert_eq!(nonzero_or(0, 64), 64);
    assert_eq!(nonzero_or(32, 64), 32);
}

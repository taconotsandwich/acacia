use super::*;

#[test]
fn set_and_test() {
    let mut b = VisibilityBitset2D::new();
    assert!(!b.test(0));
    b.set(0);
    b.set(65);
    b.set(127);
    assert!(b.test(0));
    assert!(!b.test(1));
    assert!(b.test(65));
    assert!(b.test(127));
    assert!(!b.test(128));
}

#[test]
fn clear_keeps_capacity() {
    let mut b = VisibilityBitset2D::new();
    b.set(100);
    let before = b.bits.len();
    b.clear();
    assert_eq!(b.bits.len(), before);
    assert!(!b.test(100));
}

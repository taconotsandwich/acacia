use super::sync::Once;

#[test]
fn once_initializes_once_and_returns_the_same_reference() {
    let once = Once::new();
    let first = once.get_or_init(|| 17);
    let second = once.get_or_init(|| 29);

    assert_eq!(*first, 17);
    assert!(core::ptr::eq(first, second));
    assert!(core::ptr::eq(
        first,
        once.get().expect("once is initialized")
    ));
}

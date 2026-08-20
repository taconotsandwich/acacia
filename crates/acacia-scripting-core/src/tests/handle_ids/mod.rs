use super::*;

#[test]
fn alloc_handle_returns_nonzero() {
    let h = alloc_handle();
    assert_ne!(h, 0);
}

#[test]
fn alloc_handle_returns_unique_values() {
    let h1 = alloc_handle();
    let h2 = alloc_handle();
    assert_ne!(h1, h2);
}

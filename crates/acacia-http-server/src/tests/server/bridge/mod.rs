use super::{IngressBudget, lock};

impl IngressBudget {
    fn reserved_bytes(&self) -> usize {
        *lock(&self.reserved)
    }
}

#[test]
fn ingress_reservations_are_atomic_and_release_exactly_once() {
    let budget = IngressBudget::new(10);
    let mut first = budget.reservation();
    let mut second = budget.reservation();

    assert!(first.try_grow(6));
    assert!(second.try_grow(4));
    assert_eq!(budget.reserved_bytes(), 10);
    assert!(!second.try_grow(1));
    assert_eq!(second.bytes(), 4);
    assert_eq!(budget.reserved_bytes(), 10);

    first.shrink_to(3);
    assert_eq!(budget.reserved_bytes(), 7);
    assert!(second.try_grow(3));
    assert_eq!(budget.reserved_bytes(), 10);

    drop(first);
    assert_eq!(budget.reserved_bytes(), 7);
    drop(second);
    assert_eq!(budget.reserved_bytes(), 0);
}

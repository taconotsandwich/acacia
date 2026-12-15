use super::*;
use proptest::prelude::*;

fn make_access(reads: &[usize], writes: &[usize]) -> Access {
    let mut access = Access::new();
    let mut seen_reads = HashSet::new();
    let mut seen_writes = HashSet::new();
    for &read in reads {
        if seen_reads.insert(read) && !seen_writes.contains(&read) {
            access.add_component_read(ComponentTypeId::from_raw_unchecked(read));
        }
    }
    for &write in writes {
        if seen_writes.insert(write) && !seen_reads.contains(&write) {
            access.add_component_write(ComponentTypeId::from_raw_unchecked(write));
        }
    }
    access
}

proptest! {
    #[test]
    fn conflict_is_symmetric(
        reads_a in proptest::collection::vec(0usize..8, 0..4),
        writes_a in proptest::collection::vec(0usize..8, 0..4),
        reads_b in proptest::collection::vec(0usize..8, 0..4),
        writes_b in proptest::collection::vec(0usize..8, 0..4),
    ) {
        let a = make_access(&reads_a, &writes_a);
        let b = make_access(&reads_b, &writes_b);
        prop_assert_eq!(a.conflicts_with(&b), b.conflicts_with(&a));
    }
}

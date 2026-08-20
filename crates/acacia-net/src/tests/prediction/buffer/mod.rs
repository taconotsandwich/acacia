use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
struct DummyInput(u32);

#[test]
fn next_seq_is_monotonic_from_zero() {
    let mut b: InputBuffer<DummyInput> = InputBuffer::new();
    assert_eq!(b.next_seq(), InputSeq(0));
    assert_eq!(b.next_seq(), InputSeq(1));
    assert_eq!(b.next_seq(), InputSeq(2));
}

#[test]
fn push_keeps_insertion_order() {
    let mut b: InputBuffer<DummyInput> = InputBuffer::with_capacity(8);
    for i in 0..4 {
        let s = b.next_seq();
        b.push(InputFrame {
            seq: s,
            input: DummyInput(i),
        });
    }
    let collected: Vec<u32> = b.iter().map(|f| f.input.0).collect();
    assert_eq!(collected, vec![0, 1, 2, 3]);
}

#[test]
fn drop_up_to_removes_confirmed_inputs() {
    let mut b: InputBuffer<DummyInput> = InputBuffer::with_capacity(8);
    for i in 0..5 {
        let s = b.next_seq();
        b.push(InputFrame {
            seq: s,
            input: DummyInput(i),
        });
    }
    b.drop_up_to(InputSeq(2));
    let collected: Vec<u32> = b.iter().map(|f| f.input.0).collect();
    assert_eq!(collected, vec![3, 4]);
}

#[test]
fn drop_up_to_handles_empty_and_no_match() {
    let mut b: InputBuffer<DummyInput> = InputBuffer::with_capacity(8);
    b.drop_up_to(InputSeq(99)); // empty -- no panic
    assert!(b.is_empty());

    // Insert a few and drop with a cutoff older than anything buffered.
    for i in 5..8 {
        let s = b.next_seq();
        b.push(InputFrame {
            seq: s,
            input: DummyInput(i),
        });
    }
    let before_len = b.len();
    // Buffer holds seqs [0, 1, 2]; cutoff = ... wait, next_seq starts
    // at 0 so the buffer holds 0, 1, 2 with inputs 5, 6, 7. Drop with
    // cutoff = u32::MAX/2 (way ahead): drops everything.
    // Use an older cutoff (FIRST) and verify only seq 0 is dropped.
    b.drop_up_to(InputSeq(0));
    assert_eq!(b.len(), before_len - 1);
}

#[test]
fn iter_after_returns_unconfirmed_inputs() {
    let mut b: InputBuffer<DummyInput> = InputBuffer::with_capacity(8);
    for i in 0..5 {
        let s = b.next_seq();
        b.push(InputFrame {
            seq: s,
            input: DummyInput(i),
        });
    }
    let collected: Vec<u32> = b.iter_after(InputSeq(2)).map(|f| f.input.0).collect();
    assert_eq!(collected, vec![3, 4]);
}

#[test]
fn eviction_drops_oldest_when_capacity_exceeded() {
    let mut b: InputBuffer<DummyInput> = InputBuffer::with_capacity(3);
    for i in 0..5 {
        let s = b.next_seq();
        b.push(InputFrame {
            seq: s,
            input: DummyInput(i),
        });
    }
    assert_eq!(b.len(), 3);
    let collected: Vec<u32> = b.iter().map(|f| f.input.0).collect();
    // Oldest two evicted: 0, 1 -> remaining 2, 3, 4.
    assert_eq!(collected, vec![2, 3, 4]);
}

use super::*;

fn filled(capacity: usize, seqs: impl IntoIterator<Item = u32>) -> InputBuffer<u32> {
    let mut buffer = InputBuffer::with_capacity(capacity);
    for seq in seqs {
        buffer.push(InputFrame {
            seq: InputSeq(seq),
            input: seq,
        });
    }
    buffer
}

fn inputs(buffer: &InputBuffer<u32>) -> Vec<u32> {
    buffer.iter().map(|frame| frame.input).collect()
}

#[test]
fn push_keeps_insertion_order() {
    let buffer = filled(8, 0..4);
    assert_eq!(inputs(&buffer), [0, 1, 2, 3]);
    assert_eq!(buffer.last_seq(), Some(InputSeq(3)));
}

#[test]
fn drop_up_to_removes_confirmed_inputs() {
    let mut buffer = filled(8, 0..5);
    buffer.drop_up_to(InputSeq(2));
    assert_eq!(inputs(&buffer), [3, 4]);
}

#[test]
fn drop_up_to_crosses_the_sequence_wrap() {
    let mut buffer = filled(8, [u32::MAX - 1, u32::MAX, 0, 1]);
    buffer.drop_up_to(InputSeq(u32::MAX));
    assert_eq!(inputs(&buffer), [0, 1]);
}

#[test]
fn drop_up_to_keeps_every_input_after_an_old_cutoff() {
    let mut empty = InputBuffer::<u32>::with_capacity(8);
    empty.drop_up_to(InputSeq(99));
    assert!(empty.is_empty());
    assert_eq!(empty.last_seq(), None);

    let mut buffer = filled(8, 5..8);
    buffer.drop_up_to(InputSeq(4));
    assert_eq!(inputs(&buffer), [5, 6, 7]);
    assert!(!buffer.is_empty());
}

#[test]
fn eviction_drops_oldest_when_capacity_exceeded() {
    let buffer = filled(3, 0..5);
    assert_eq!(buffer.capacity(), 3);
    assert_eq!(buffer.len(), 3);
    assert_eq!(inputs(&buffer), [2, 3, 4]);
}

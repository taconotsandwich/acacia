use alloc::vec::Vec;

use super::*;

fn ring(capacity: usize, policy: OverflowPolicy) -> RingBuffer<i32> {
    RingBuffer::new(NonZeroUsize::new(capacity).unwrap(), policy)
}

fn values(buffer: &RingBuffer<i32>) -> Vec<i32> {
    (0..buffer.len()).map(|index| buffer[index]).collect()
}

#[test]
fn a_new_buffer_is_empty_at_its_capacity() {
    let buffer = ring(4, OverflowPolicy::Error);

    assert_eq!((buffer.len(), buffer.capacity()), (0, 4));
    assert!(buffer.is_empty());
    assert!(!buffer.is_full());
    assert_eq!((buffer.front(), buffer.back()), (None, None));
    assert_eq!(OverflowPolicy::default(), OverflowPolicy::Error);
}

#[test]
fn push_and_pop_keep_first_in_first_out_order() {
    let mut buffer = ring(4, OverflowPolicy::Error);
    for value in [10, 20, 30] {
        assert_eq!(buffer.push(value), Ok(()));
    }

    assert_eq!(buffer.len(), 3);
    assert_eq!(buffer.pop(), Some(10));
    assert_eq!(buffer.pop(), Some(20));
    assert_eq!(buffer.pop(), Some(30));
    assert_eq!(buffer.pop(), None);
    assert!(buffer.is_empty());
}

#[test]
fn a_full_buffer_under_error_hands_the_value_back_and_keeps_its_values() {
    let mut buffer = ring(2, OverflowPolicy::Error);
    buffer.push(1).unwrap();
    buffer.push(2).unwrap();

    assert!(buffer.is_full());
    assert_eq!(buffer.push(3), Err(3));
    assert_eq!(values(&buffer), [1, 2]);
}

#[test]
fn a_full_buffer_under_overwrite_oldest_drops_its_front() {
    let mut buffer = ring(3, OverflowPolicy::OverwriteOldest);
    for value in 1..=5 {
        assert_eq!(buffer.push(value), Ok(()));
    }

    assert_eq!(buffer.len(), 3);
    assert_eq!(values(&buffer), [3, 4, 5]);
    assert_eq!((buffer.front(), buffer.back()), (Some(&3), Some(&5)));

    let mut single = ring(1, OverflowPolicy::OverwriteOldest);
    single.push(1).unwrap();
    assert_eq!(single.front(), Some(&1));
    single.push(2).unwrap();
    assert_eq!((single.front(), single.back(), single.len()), (Some(&2), Some(&2), 1));
}

#[test]
fn indexes_count_from_the_oldest_value_through_a_wrap() {
    let mut buffer = ring(4, OverflowPolicy::Error);
    for value in 1..=4 {
        buffer.push(value).unwrap();
    }
    assert_eq!(buffer.pop(), Some(1));
    assert_eq!(buffer.pop(), Some(2));
    buffer.push(5).unwrap();
    buffer.push(6).unwrap();

    assert_eq!(values(&buffer), [3, 4, 5, 6]);
    assert_eq!((buffer.front(), buffer.back()), (Some(&3), Some(&6)));

    buffer[1] = 40;
    assert_eq!(values(&buffer), [3, 40, 5, 6]);
}

#[test]
#[should_panic(expected = "out of bounds access")]
fn an_index_past_the_newest_value_panics() {
    let mut buffer = ring(3, OverflowPolicy::Error);
    buffer.push(1).unwrap();
    buffer.push(2).unwrap();

    let _ = buffer[2];
}

#[test]
fn clear_empties_the_buffer_and_keeps_its_capacity() {
    let mut buffer = ring(3, OverflowPolicy::Error);
    for value in 1..=3 {
        buffer.push(value).unwrap();
    }

    buffer.clear();

    assert!(buffer.is_empty());
    assert!(!buffer.is_full());
    assert_eq!(buffer.capacity(), 3);
    buffer.push(100).unwrap();
    assert_eq!(
        (buffer.front(), buffer.back(), buffer.len()),
        (Some(&100), Some(&100), 1)
    );
}

#[test]
fn is_full_follows_the_count() {
    let mut buffer = ring(2, OverflowPolicy::Error);
    assert!(!buffer.is_full());
    buffer.push(1).unwrap();
    assert!(!buffer.is_full());
    buffer.push(2).unwrap();
    assert!(buffer.is_full());
    buffer.pop();
    assert!(!buffer.is_full());
}

#[test]
fn a_thousand_overwriting_pushes_keep_the_newest_in_order() {
    let mut buffer = ring(8, OverflowPolicy::OverwriteOldest);
    for value in 0..1000 {
        buffer.push(value).unwrap();
    }

    assert_eq!(buffer.len(), 8);
    assert_eq!(values(&buffer), (992..1000).collect::<Vec<_>>());
}

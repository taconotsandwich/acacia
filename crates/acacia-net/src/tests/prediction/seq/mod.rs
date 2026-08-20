use super::*;

#[test]
fn next_increments() {
    assert_eq!(InputSeq(0).next(), InputSeq(1));
    assert_eq!(InputSeq(5).next(), InputSeq(6));
}

#[test]
fn next_wraps_around_u32_max() {
    assert_eq!(InputSeq(u32::MAX).next(), InputSeq(0));
}

#[test]
fn cmp_wrapping_no_wrap() {
    assert_eq!(InputSeq(5).cmp_wrapping(InputSeq(3)), Ordering::Greater);
    assert_eq!(InputSeq(3).cmp_wrapping(InputSeq(5)), Ordering::Less);
    assert_eq!(InputSeq(7).cmp_wrapping(InputSeq(7)), Ordering::Equal);
}

#[test]
fn cmp_wrapping_across_wraparound() {
    // 0 is "after" u32::MAX (we just wrapped); 1 is "after" 0.
    assert_eq!(
        InputSeq(0).cmp_wrapping(InputSeq(u32::MAX)),
        Ordering::Greater
    );
    assert_eq!(InputSeq(u32::MAX).cmp_wrapping(InputSeq(0)), Ordering::Less);
    assert_eq!(
        InputSeq(1).cmp_wrapping(InputSeq(u32::MAX - 1)),
        Ordering::Greater
    );
}

#[test]
fn after_before_helpers() {
    assert!(InputSeq(10).after(InputSeq(5)));
    assert!(!InputSeq(5).after(InputSeq(10)));
    assert!(InputSeq(5).before(InputSeq(10)));
    assert!(!InputSeq(10).before(InputSeq(5)));
    assert!(InputSeq(10).at_or_after(InputSeq(10)));
    assert!(InputSeq(11).at_or_after(InputSeq(10)));
    assert!(!InputSeq(9).at_or_after(InputSeq(10)));
}

#[test]
fn at_or_after_across_wraparound() {
    // 65535 -> 65536 -> ... -> u32::MAX -> 0 -> 1
    // If "current" = 1 (after wrap) and "last_seen" = u32::MAX, current
    // is at-or-after.
    assert!(InputSeq(1).at_or_after(InputSeq(u32::MAX)));
    assert!(!InputSeq(u32::MAX).at_or_after(InputSeq(1)));
}

#[test]
fn u16_style_wraparound_sequence() {
    // The spec calls out the 65534, 65535, 0 case in W4 scope. With u32
    // semantics the equivalent boundary is at u32::MAX. Verify both ends
    // behave the same way.
    let seqs = [
        InputSeq(u32::MAX - 1),
        InputSeq(u32::MAX),
        InputSeq(0),
        InputSeq(1),
    ];
    for w in seqs.windows(2) {
        assert!(w[1].after(w[0]), "{:?} should be after {:?}", w[1], w[0]);
    }
}

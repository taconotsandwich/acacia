use super::*;

impl ActivityBits {
    pub(crate) fn proof_word(bits: u64) -> ActivityBits {
        ActivityBits {
            inactive: alloc::vec![bits],
            activation: Vec::from([RowActivation::default(); 64]),
            chunk_max: alloc::vec![RowActivation::default()],
            max: RowActivation::default(),
        }
    }
}

#[kani::proof]
#[kani::unwind(3)]
fn bit_edits_and_chunk_masks() {
    let bits: u64 = kani::any();
    let row: usize = kani::any();
    let observed: usize = kani::any();
    let inactive: bool = kani::any();
    kani::assume(row < 64 && observed < 64);
    let mut track = ActivityBits::proof_word(bits);
    track.set_inactive(row, inactive);
    assert_eq!(
        track.inactive(observed),
        if row == observed {
            inactive
        } else {
            bits & (1 << observed) != 0
        }
    );
    let expected = if inactive {
        bits | (1 << row)
    } else {
        bits & !(1 << row)
    };
    assert_eq!(track.inactive_word(0), expected);
    assert_eq!(track.chunk_inactive(0), expected == u64::MAX);
    assert_eq!(track.chunk_any_inactive(0), expected != 0);
    assert!(!track.chunk_inactive(1));
    assert!(!track.chunk_any_inactive(1));
    kani::cover!(true, "proof input is reachable");
}

#[kani::proof]
#[kani::unwind(3)]
fn move_across_word_boundary() {
    let bits: u64 = kani::any();
    let tail: bool = kani::any();
    let row: usize = kani::any();
    let observed: usize = kani::any();
    kani::assume(row <= 64 && observed < 64);
    let mut track = ActivityBits::proof_word(bits);
    let activation = RowActivation {
        activated: kani::any(),
        deactivated: kani::any(),
    };
    track.push(tail, activation);
    assert_eq!(track.inactive(64), tail);
    assert_eq!(track.chunk_inactive(1), tail);
    assert_eq!(track.activation(64), activation);
    track.swap_remove(row);
    assert_eq!(track.activation.len(), 64);
    assert_eq!(track.inactive.len(), 1);
    assert_eq!(track.chunk_max.len(), 1);
    assert_eq!(
        track.inactive(observed),
        if observed == row {
            tail
        } else {
            bits & (1 << observed) != 0
        }
    );
    assert_eq!(
        track.activation(observed),
        if observed == row {
            activation
        } else {
            RowActivation::default()
        }
    );
    if row < 64 {
        assert!(track.chunk_max[0].activated >= activation.activated);
        assert!(track.chunk_max[0].deactivated >= activation.deactivated);
    }
    kani::cover!(true, "proof input is reachable");
}

#[kani::proof]
#[kani::unwind(3)]
fn activation_stamps() {
    let mut track = ActivityBits::default();
    let before = RowActivation {
        activated: kani::any(),
        deactivated: kani::any(),
    };
    let cursor: ChangeCursor = kani::any();
    let active: bool = kani::any();
    kani::assume(cursor >= before.activated && cursor >= before.deactivated);
    track.push(false, before);
    track.stamp(0, active, cursor);
    let after = track.activation(0);
    assert_eq!(after.activated, if active { cursor } else { before.activated });
    assert_eq!(after.deactivated, if active { before.deactivated } else { cursor });
    let read = ChangeRead::new(kani::any(), cursor);
    assert_eq!(track.activated_may_match(read), after.activated > read.after());
    assert_eq!(track.deactivated_may_match(read), after.deactivated > read.after());
    assert_eq!(track.activated_chunk_may_match(0, read), after.activated > read.after());
    assert_eq!(
        track.deactivated_chunk_may_match(0, read),
        after.deactivated > read.after()
    );
    kani::cover!(true, "proof input is reachable");
}

#[kani::proof]
#[kani::unwind(3)]
fn component_enable_transition() {
    let mut track = ActivityBits::default();
    let before = RowActivation {
        activated: kani::any(),
        deactivated: kani::any(),
    };
    let cursor: ChangeCursor = kani::any();
    kani::assume(cursor >= before.activated && cursor >= before.deactivated);
    let enabled: bool = kani::any();
    let enableable: bool = kani::any();
    let inactive_before: bool = kani::any();
    let row_active: bool = kani::any();
    track.push(inactive_before, before);
    assert_eq!(
        track.set_enabled(0, enabled, row_active, cursor, enableable),
        enableable
    );
    assert_eq!(track.inactive(0), if enableable { !enabled } else { inactive_before });
    let after = track.activation(0);
    assert_eq!(
        after.activated,
        if enableable && row_active && enabled {
            cursor
        } else {
            before.activated
        }
    );
    assert_eq!(
        after.deactivated,
        if enableable && row_active && !enabled {
            cursor
        } else {
            before.deactivated
        }
    );
    assert_eq!(
        track.set_enabled(0, enabled, row_active, cursor, enableable),
        enableable
    );
    assert_eq!(track.activation(0), after);
    assert_eq!(track.inactive(0), if enableable { !enabled } else { inactive_before });
    kani::cover!(true, "proof input is reachable");
}

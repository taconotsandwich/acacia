//! What the playlist panel names: the undo step each gesture on the tree makes,
//! and how a group picks what it plays.

use acacia_audio::SelectionMode;

use super::{
    ADD_GROUP, ADD_SEGMENT, DOWN, INHERIT_BUS, INHERIT_PARAMETERS, INTO, MAKE, OUT, RANDOM, RANDOM_NO_REPEAT, REMOVE,
    ROW, SEQUENTIAL, SHUFFLE, UNGROUP, UP, WRAP, gesture_label, selection_text,
};

#[test]
fn every_gesture_on_the_tree_is_one_named_undo_step() {
    let gestures = [
        (ADD_SEGMENT, "Add Playlist Segment"),
        (ADD_GROUP, "Add Playlist Group"),
        (REMOVE, "Remove Playlist Entry"),
        (UP, "Move Playlist Entry"),
        (DOWN, "Move Playlist Entry"),
        (INTO, "Move Playlist Entry Into Group"),
        (OUT, "Move Playlist Entry Out of Group"),
        (WRAP, "Wrap Playlist Entry in Group"),
        (UNGROUP, "Ungroup Playlist Entry"),
    ];
    for (id, label) in gestures {
        assert_eq!(gesture_label(id), Some(label), "{id}");
    }
    // Picking a row, making the playlist and the group's switches edit in place.
    for id in [
        ROW,
        MAKE,
        SEQUENTIAL,
        SHUFFLE,
        RANDOM,
        RANDOM_NO_REPEAT,
        INHERIT_PARAMETERS,
        INHERIT_BUS,
    ] {
        assert_eq!(gesture_label(id), None, "{id}");
    }
}

#[test]
fn a_group_says_how_it_picks_among_its_children() {
    assert_eq!(
        selection_text(SelectionMode::Sequential),
        "sequential: every child in order each pass"
    );
    assert_eq!(
        selection_text(SelectionMode::Shuffle),
        "shuffle: every child in a new order each pass"
    );
    assert_eq!(
        selection_text(SelectionMode::Random),
        "random: one child by weight each pass"
    );
    assert_eq!(
        selection_text(SelectionMode::RandomNoRepeat),
        "random no repeat: one child by weight each pass, never the same twice"
    );
}

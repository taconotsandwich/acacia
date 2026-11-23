//! The playlist's gestures on the text they save.

#[path = "playlist/engine.rs"]
mod engine;

use std::collections::BTreeMap;

use acacia_audio::{AudioEventDefinition, Instrument, SelectionMode};
use acacia_audio_device::{
    event::child_options::ChildOptions, event::playlist::MusicPlaylist,
    event::playlist::PlaylistItem, event::stinger::StingerTable,
};

use super::super::fields::refusal;
use super::super::playlist::{
    ADD_GROUP, ADD_SEGMENT, DOWN, EVENT, INHERIT_BUS, INHERIT_PARAMETERS, INTO, LOOPS, MAKE, OUT,
    PARAMETERS, RANDOM, RANDOM_NO_REPEAT, REMOVE, SEQUENTIAL, SHUFFLE, UNGROUP, UP, WEIGHT, WRAP,
    apply_click, apply_gesture, apply_text, deepest, make_playlist, parameters_text,
    parse_parameters, tree_rows,
};
use super::super::timeline::{MARKERS, apply_text as timeline_text};
use super::schedule::every_instrument;
use super::{authored, event_playing, parse};

const HEADER: &str = "# Authored by hand.\n";
const HAND_WRITTEN: &str = "# Authored by hand.\ntype = \"acacia.audio.audioevent\"\nname = \"score\"\nbus = \"Master\"\npriority = 128\nmax_instances = 32\nstealing = \"oldest\"\n# An author's own key.\nauthor_note = \"kept\"\n\n[instrument]\ntype = \"playlist\"\n\n[instrument.root]\ntype = \"group\"\nselection = \"sequential\"\n\n[[instrument.root.children]]\ntype = \"segment\"\nevent = \"bank:1/a\"\n\n[[instrument.root.children]]\ntype = \"segment\"\nevent = \"bank:1/b\"\n\n[[instrument.stingers.entries]]\ntrigger = \"hit\"\nevent = \"bank:1/sting\"\ndont_repeat_seconds = 2.5\n";

/// The saved text and the selected entry, walked the way the panel walks them.
struct Author {
    text: String,
    selected: Vec<usize>,
}

impl Author {
    /// An event a person made a playlist of, not yet holding anything.
    fn new() -> Self {
        Self::of(&authored(&event_playing("one"), |event| {
            make_playlist(event).unwrap();
        }))
    }

    fn of(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            selected: Vec::new(),
        }
    }

    fn event(&self) -> AudioEventDefinition {
        toml::from_str(&self.text).unwrap()
    }

    fn playlist(&self) -> MusicPlaylist {
        match self.event().instrument {
            Instrument::Playlist(playlist) => playlist,
            other => panic!("{other:?} is no playlist"),
        }
    }

    fn rows(&self) -> Vec<String> {
        tree_rows(&self.playlist().root)
            .into_iter()
            .map(|row| row.label)
            .collect()
    }

    fn select(&mut self, path: &[usize]) {
        self.selected = path.to_vec();
    }

    fn press(&mut self, id: &str, reference: &str) {
        let selected = self.selected.clone();
        let mut after = Vec::new();
        self.text = authored(&self.text, |event| {
            after = apply_gesture(event, &selected, id, reference).unwrap();
        });
        self.selected = after;
    }

    fn add(&mut self, reference: &str) {
        self.press(ADD_SEGMENT, reference);
    }

    fn type_into(&mut self, id: &str, text: &str) {
        let selected = self.selected.clone();
        self.text = authored(&self.text, |event| {
            apply_text(event, &selected, id, text).unwrap();
        });
    }

    fn click(&mut self, id: &str) {
        let selected = self.selected.clone();
        self.text = authored(&self.text, |event| {
            apply_click(event, &selected, id).unwrap();
        });
    }

    /// Why the gesture does not happen, which leaves the document as it was.
    fn refused(&self, id: &str) -> String {
        let mut event = self.event();
        apply_gesture(&mut event, &self.selected, id, "")
            .unwrap_err()
            .message
    }
}

fn three() -> Author {
    let mut author = Author::new();
    for name in ["a", "b", "c"] {
        author.add(name);
    }
    author
}

fn segment(event: &str, loop_count: u32, weight: f32) -> PlaylistItem {
    PlaylistItem::Segment {
        event: event.to_owned(),
        loop_count,
        weight,
    }
}

fn group(
    selection: SelectionMode,
    children: Vec<PlaylistItem>,
    loop_count: u32,
    weight: f32,
) -> PlaylistItem {
    PlaylistItem::Group {
        selection,
        children,
        loop_count,
        weight,
    }
}

#[test]
fn every_field_the_schema_holds_survives_the_save_and_the_read() {
    let mut author = Author::new();
    author.add("bank:1/first");
    author.type_into(EVENT, " bank:1/a ");
    author.type_into(LOOPS, "0");
    author.type_into(WEIGHT, "2.5");
    author.press(ADD_GROUP, "bank:1/b");
    author.click(SHUFFLE);
    author.type_into(LOOPS, "3");
    author.type_into(WEIGHT, "0.5");
    author.press(ADD_GROUP, "bank:1/c");
    author.click(RANDOM);
    author.press(ADD_GROUP, "bank:1/d");
    author.click(RANDOM_NO_REPEAT);
    author.select(&[]);
    author.click(SHUFFLE);
    author.click(SEQUENTIAL);
    author.type_into(LOOPS, "7");
    author.type_into(WEIGHT, "1.5");
    author.type_into(PARAMETERS, "mood = 0.25, tempo=2\nwet=1");
    author.click(INHERIT_PARAMETERS);
    author.click(INHERIT_BUS);

    let expected = MusicPlaylist {
        root: group(
            SelectionMode::Sequential,
            vec![
                segment("bank:1/a", 0, 2.5),
                group(
                    SelectionMode::Shuffle,
                    vec![
                        segment("bank:1/b", 1, 1.0),
                        group(
                            SelectionMode::Random,
                            vec![
                                segment("bank:1/c", 1, 1.0),
                                group(
                                    SelectionMode::RandomNoRepeat,
                                    vec![segment("bank:1/d", 1, 1.0)],
                                    1,
                                    1.0,
                                ),
                            ],
                            1,
                            1.0,
                        ),
                    ],
                    3,
                    0.5,
                ),
            ],
            7,
            1.5,
        ),
        stingers: StingerTable::default(),
        child: ChildOptions {
            parameters: BTreeMap::from([
                ("mood".to_owned(), 0.25),
                ("tempo".to_owned(), 2.0),
                ("wet".to_owned(), 1.0),
            ]),
            inherit_parameters: true,
            inherit_bus: true,
        },
    };
    assert!(author.text.starts_with(HEADER), "{}", author.text);
    assert_eq!(
        parse(&author.text).instrument,
        Instrument::Playlist(expected)
    );

    // Saving what was read writes nothing new.
    assert_eq!(authored(&author.text, |_| {}), author.text);
    assert_eq!(
        parameters_text(&author.playlist().child.parameters),
        "mood=0.25, tempo=2, wet=1"
    );

    // Each switch goes back the way it came.
    author.click(INHERIT_PARAMETERS);
    author.click(INHERIT_BUS);
    author.type_into(PARAMETERS, "");
    assert_eq!(author.playlist().child, ChildOptions::default());
}

#[test]
fn gestures_leave_stingers_comments_and_unknown_keys_alone() {
    let before = parse(HAND_WRITTEN);
    let Instrument::Playlist(written) = &before.instrument else {
        panic!("the text holds a playlist");
    };
    assert_eq!(written.stingers.entries.len(), 1);

    let mut author = Author::of(HAND_WRITTEN);
    author.select(&[1]);
    author.press(UP, "");
    author.press(WRAP, "");
    author.type_into(LOOPS, "2");
    author.add("bank:1/c");
    author.select(&[]);
    author.type_into(PARAMETERS, "mood=1");

    let saved = author.playlist();
    assert_eq!(saved.stingers, written.stingers);
    for part in [
        "# Authored by hand.",
        "# An author's own key.",
        "author_note = \"kept\"",
    ] {
        assert!(author.text.contains(part), "{part} in {}", author.text);
    }
    assert_eq!(
        author.rows(),
        [
            "sequential group of 2",
            "|   sequential group of 2, 2 times",
            "|   |   bank:1/b",
            "|   |   bank:1/c",
            "|   bank:1/a",
        ]
    );
    parse(&author.text);
}

#[test]
fn a_new_entry_goes_into_a_selected_group_or_after_a_selected_segment() {
    let mut author = Author::new();
    assert_eq!(author.rows(), ["sequential group of 0"]);
    author.add("a");
    assert_eq!(author.selected, [0]);
    author.add("b");
    assert_eq!(author.selected, [1]);
    author.select(&[0]);
    author.add("c");
    assert_eq!(author.selected, [1]);
    author.select(&[]);
    author.add("d");
    assert_eq!(author.selected, [3]);
    author.press(ADD_GROUP, "e");
    assert_eq!(author.selected, [4]);
    author.add("f");
    assert_eq!(author.selected, [4, 1]);
    assert_eq!(
        author.rows(),
        [
            "sequential group of 5",
            "|   a",
            "|   c",
            "|   b",
            "|   d",
            "|   sequential group of 2",
            "|   |   e",
            "|   |   f",
        ]
    );
    parse(&author.text);
}

#[test]
fn a_root_of_one_segment_becomes_a_sequence_for_what_follows_it() {
    let mut author = Author::new();
    author.add("a");
    author.select(&[]);
    author.press(UNGROUP, "");
    assert_eq!(author.rows(), ["a"]);
    assert_eq!(author.selected, [0usize; 0]);
    parse(&author.text);

    author.add("b");
    assert_eq!(author.rows(), ["sequential group of 2", "|   a", "|   b"]);
    assert_eq!(author.selected, [1]);
}

#[test]
fn moving_trades_places_with_a_neighbour_and_stops_at_the_ends() {
    let mut author = three();
    let order = |author: &Author| author.rows()[1..].join(" ").replace("|   ", "");
    assert_eq!(author.selected, [2]);

    let held = author.text.clone();
    author.press(DOWN, "");
    assert_eq!(author.text, held, "the end of the list holds it");
    assert_eq!(author.selected, [2]);

    author.press(UP, "");
    assert_eq!(order(&author), "a c b");
    assert_eq!(author.selected, [1]);
    author.press(UP, "");
    assert_eq!(order(&author), "c a b");
    assert_eq!(author.selected, [0]);

    let held = author.text.clone();
    author.press(UP, "");
    assert_eq!(author.text, held, "the top of the list holds it");
    author.press(DOWN, "");
    assert_eq!(order(&author), "a c b");

    author.select(&[]);
    let held = author.text.clone();
    author.press(UP, "");
    author.press(DOWN, "");
    assert_eq!(author.text, held, "the root has no neighbours");
}

#[test]
fn entries_move_into_and_out_of_groups_and_groups_come_and_go() {
    let mut author = three();
    author.select(&[1]);
    author.press(WRAP, "");
    assert_eq!(author.selected, [1]);
    author.select(&[2]);
    author.press(INTO, "");
    assert_eq!(author.selected, [1, 1]);
    assert_eq!(
        author.rows(),
        [
            "sequential group of 2",
            "|   a",
            "|   sequential group of 2",
            "|   |   b",
            "|   |   c",
        ]
    );

    author.press(OUT, "");
    assert_eq!(author.selected, [2]);
    author.select(&[1]);
    author.press(UNGROUP, "");
    assert_eq!(author.selected, [1]);
    assert_eq!(
        author.rows(),
        ["sequential group of 3", "|   a", "|   b", "|   c"]
    );

    author.select(&[]);
    author.press(WRAP, "");
    assert_eq!(
        author.rows()[..2],
        ["sequential group of 1", "|   sequential group of 3"]
    );
    author.press(UNGROUP, "");
    assert_eq!(
        author.rows(),
        ["sequential group of 3", "|   a", "|   b", "|   c"]
    );
    parse(&author.text);
}

#[test]
fn a_gesture_with_nowhere_to_go_is_refused_in_words() {
    let mut author = three();
    author.select(&[1]);
    assert!(author.refused(INTO).contains("just below a group"));
    author.select(&[0]);
    assert!(author.refused(INTO).contains("just below a group"));
    assert!(author.refused(OUT).contains("nested group"));
    assert!(author.refused(UNGROUP).contains("Only a group"));
    author.select(&[]);
    assert!(author.refused(INTO).contains("just below a group"));
    assert!(author.refused(OUT).contains("nested group"));
    assert!(author.refused(REMOVE).contains("keeps its root"));
    assert!(author.refused(UNGROUP).contains("a group of one"));
}

#[test]
fn removing_selects_what_took_its_place_and_an_empty_group_does_not_save() {
    let mut author = three();
    author.select(&[1]);
    author.press(REMOVE, "");
    assert_eq!(author.selected, [1]);
    assert_eq!(author.rows(), ["sequential group of 2", "|   a", "|   c"]);
    author.press(REMOVE, "");
    assert_eq!(author.selected, [0]);
    assert_eq!(refusal(&author.event()), "");
    author.press(REMOVE, "");
    assert_eq!(author.selected, [0usize; 0]);
    assert_eq!(author.rows(), ["sequential group of 0"]);
    assert!(refusal(&author.event()).contains("at least one child"));
}

#[test]
fn leaving_a_group_with_nothing_is_the_runtimes_to_refuse() {
    let mut author = three();
    author.select(&[1]);
    author.press(WRAP, "");
    author.select(&[1, 0]);
    author.press(OUT, "");
    assert!(refusal(&author.event()).contains("at least one child"));
}

#[test]
fn the_runtime_decides_what_saves() {
    let mut author = three();
    assert_eq!(refusal(&author.event()), "");
    author.select(&[0]);
    author.type_into(WEIGHT, "0");
    assert!(refusal(&author.event()).contains("finite and positive"));
    author.type_into(WEIGHT, "1");
    author.type_into(EVENT, "  ");
    assert!(refusal(&author.event()).contains("must not be empty"));
    author.type_into(EVENT, "a");

    // A new segment named nothing is the same empty event.
    author.add("");
    assert!(refusal(&author.event()).contains("must not be empty"));

    let mut event = three().event();
    for _ in 0..14 {
        apply_gesture(&mut event, &[], WRAP, "").unwrap();
    }
    assert_eq!(refusal(&event), "");
    apply_gesture(&mut event, &[], WRAP, "").unwrap();
    assert!(refusal(&event).contains("levels deep"));
}

#[test]
fn a_field_the_runtime_cannot_read_is_refused_where_it_was_typed() {
    let mut event = three().event();
    let held = event.clone();
    for (path, id, text, reason) in [
        (&[0][..], LOOPS, "-1", "not a loop count"),
        (&[0][..], LOOPS, "twice", "not a loop count"),
        (&[0][..], WEIGHT, "heavy", "not a number"),
        (&[][..], PARAMETERS, "mood", "<parameter>=<value>"),
        (&[][..], PARAMETERS, "mood=much", "not a number"),
        (&[][..], EVENT, "a", "plays what it holds"),
        (&[9][..], LOOPS, "1", "No entry"),
    ] {
        let refused = apply_text(&mut event, path, id, text).unwrap_err();
        assert!(refused.message.contains(reason), "{}", refused.message);
    }
    let refused = apply_click(&mut event, &[0], SHUFFLE).unwrap_err();
    assert!(refused.message.contains("Only a group"));
    assert_eq!(event, held);

    assert_eq!(
        parse_parameters("a=1,\n b = 2.5 ,, ").unwrap(),
        BTreeMap::from([("a".to_owned(), 1.0), ("b".to_owned(), 2.5)])
    );
}

#[test]
fn rows_name_every_entry_in_reading_order() {
    let root = group(
        SelectionMode::Sequential,
        vec![
            segment("a", 3, 2.0),
            group(
                SelectionMode::RandomNoRepeat,
                vec![segment("b", 0, 1.0), segment("", 1, 1.0)],
                1,
                1.0,
            ),
        ],
        1,
        1.0,
    );
    let rows = tree_rows(&root);
    let paths: Vec<_> = rows.iter().map(|row| row.path.as_slice()).collect();
    let empty: &[usize] = &[];
    assert_eq!(paths, [empty, &[0], &[1], &[1, 0], &[1, 1]]);
    let labels: Vec<_> = rows.iter().map(|row| row.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "sequential group of 2",
            "|   a, 3 times, weight 2",
            "|   random no repeat group of 2",
            "|   |   b, until stopped",
            "|   |   segment of no event",
        ]
    );

    assert_eq!(deepest(&root, &[1, 1]), [1, 1]);
    assert_eq!(deepest(&root, &[1, 5]), [1]);
    assert_eq!(deepest(&root, &[0, 0]), [0]);
    assert_eq!(deepest(&root, &[9]), [0usize; 0]);
}

#[test]
fn any_instrument_becomes_a_playlist_that_waits_for_a_segment() {
    for instrument in every_instrument() {
        let mut event = parse(&event_playing("one"));
        event.instrument = instrument;
        let was = format!("{:?}", event.instrument);
        apply_click(&mut event, &[], MAKE).unwrap_or_else(|refused| {
            panic!("{was}: {}", refused.message);
        });
        let Instrument::Playlist(playlist) = &event.instrument else {
            panic!("{was} stayed");
        };
        assert_eq!(playlist.stingers, StingerTable::default());
        assert_eq!(playlist.child, ChildOptions::default());
        assert!(refusal(&event).contains("at least one child"), "{was}");
    }

    // The first segment makes it one the runtime reads, and the saved file says so.
    let mut author = Author::new();
    assert!(author.text.starts_with(HEADER), "{}", author.text);
    assert!(!author.text.contains("clip"), "{}", author.text);
    author.add("a");
    assert!(matches!(
        parse(&author.text).instrument,
        Instrument::Playlist(_)
    ));
}

#[test]
fn making_keeps_a_playlist_and_refuses_what_a_playlist_cannot_hold() {
    let mut event = parse(HAND_WRITTEN);
    let held = event.clone();
    make_playlist(&mut event).unwrap();
    assert_eq!(event, held);

    let mut event = parse(&event_playing("one"));
    timeline_text(&mut event, MARKERS, "0.1 intro").unwrap();
    let held = event.clone();
    let refused = make_playlist(&mut event).unwrap_err();
    assert!(
        refused.message.contains("cannot become a playlist"),
        "{}",
        refused.message
    );
    assert_eq!(event, held);

    let mut event = parse(&event_playing("one"));
    let refused = apply_text(&mut event, &[], LOOPS, "2").unwrap_err();
    assert!(
        refused.message.contains("no playlist"),
        "{}",
        refused.message
    );
}

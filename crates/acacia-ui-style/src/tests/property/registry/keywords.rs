use super::*;
use crate::computed::ComputedStyle;

/// The shapes a pointer may be told to take are a closed list, and the row is
/// where that list is written down. A spelling missing here is a cursor an
/// author can ask for and never get; a spelling that means the same as another
/// is a shape the window can never be told apart from it.
#[test]
fn the_cursor_row_offers_every_shape_and_no_two_alike() {
    let row = descriptor_by_name("cursor").expect("`cursor` has a descriptor");
    assert_eq!(
        row.keywords(),
        [
            "auto",
            "default",
            "pointer",
            "text",
            "crosshair",
            "move",
            "grab",
            "grabbing",
            "not-allowed",
            "wait",
            "progress",
            "help",
            "ew-resize",
            "ns-resize",
            "nesw-resize",
            "nwse-resize",
            "col-resize",
            "row-resize",
            "none",
        ]
    );
    let mut shapes = std::collections::BTreeSet::new();
    for keyword in row.keywords() {
        let parsed = row
            .parse_value(keyword)
            .unwrap_or_else(|error| panic!("`cursor: {keyword}` must parse: {error}"));
        let mut style = ComputedStyle::default();
        row.apply(&mut style, &parsed);
        assert!(
            shapes.insert(format!("{:?}", style.cursor)),
            "`cursor: {keyword}` means what another spelling already means"
        );
    }
}

/// The two interaction policies a document authors: each row offers exactly
/// the closed set, and every spelling in it means something no other spelling
/// means.
#[test]
fn the_interaction_policy_rows_offer_exactly_their_closed_sets() {
    let events = descriptor_by_name("pointer-events").expect("`pointer-events` has a descriptor");
    assert_eq!(events.keywords(), ["auto", "none", "box-only", "box-none"]);
    let select = descriptor_by_name("user-select").expect("`user-select` has a descriptor");
    assert_eq!(select.keywords(), ["auto", "none", "text", "all"]);

    let mut policies = std::collections::BTreeSet::new();
    for keyword in select.keywords() {
        let parsed = select
            .parse_value(keyword)
            .unwrap_or_else(|error| panic!("`user-select: {keyword}` must parse: {error}"));
        let mut style = ComputedStyle::default();
        select.apply(&mut style, &parsed);
        assert!(
            policies.insert(format!("{:?}", style.user_select)),
            "`user-select: {keyword}` means what another spelling already means"
        );
    }
}

/// `pointer-events` answers two questions at once -- may the box be hit, and
/// may what it contains be hit -- and the four values are the four answers, so
/// no combination is left unauthorable and none is spelled twice.
#[test]
fn every_pointer_events_value_answers_for_the_box_and_for_its_children() {
    let row = descriptor_by_name("pointer-events").expect("`pointer-events` has a descriptor");
    let answers: Vec<(bool, bool)> = row
        .keywords()
        .iter()
        .map(|keyword| {
            let parsed = row
                .parse_value(keyword)
                .unwrap_or_else(|error| panic!("`pointer-events: {keyword}` must parse: {error}"));
            let mut style = ComputedStyle::default();
            row.apply(&mut style, &parsed);
            (
                style.pointer_events.hits_box(),
                style.pointer_events.hits_children(),
            )
        })
        .collect();
    assert_eq!(
        answers,
        [(true, true), (false, false), (true, false), (false, true)]
    );
}

use crate::test_support::popup_tooltip::*;
// A tooltip as an editor writes one: inside the control it explains, sized by
// its own words, with a caret on the edge that faces the control. It opens on
// the side it was drawn for and is shifted into view rather than flipped, its
// caret keeps pointing at the control when it is shifted, it takes no room
// from the words it is written among, and it stands in front of the document
// without covering it. A pointer holding a press raises no hint on what it
// crosses, a hint its author hid or left without words never opens, and a
// menu raised over a hint puts it away.

use super::*;

mod arrow;

/// Whether `selector` is open.
fn open(world: &World, canvas: acacia_core::Entity, selector: &str) -> bool {
    up(world, canvas, node_index(world, canvas, selector))
}

/// Interest follows keyboard focus as it follows the pointer: a control Tab
/// lands on shows its `interestfor` hint, and the hint goes when focus moves
/// on to the next control, which shows its own.
#[test]
fn keyboard_focus_shows_the_hint_its_interestfor_names() {
    let (mut world, canvas) = world();
    let away = [300.0, 300.0];
    rest(&mut world, away);
    tab_key(&mut world);
    assert_eq!(focused(&world, canvas), Some(node_index(&world, canvas, "#move")));
    rest(&mut world, away);
    assert!(open(&world, canvas, "#move-tip"));
    tab_key(&mut world);
    rest(&mut world, away);
    assert!(!open(&world, canvas, "#move-tip"));
    assert!(open(&world, canvas, "#play-tip"));
}

/// A hint is as wide as its words and 8px of room either side, 24px tall,
/// centred 5px under the control it is written in, and its caret hangs off
/// its top edge at the control's middle.
#[test]
fn a_tooltip_hangs_centred_below_the_control_it_is_written_in() {
    let (mut world, canvas) = world();
    rest(&mut world, [40.0, 30.0]);
    assert!(open(&world, canvas, "#move-tip"));
    let bubble = rect(&world, canvas, "#move-tip");
    let words = rect(&world, canvas, "#move-tip-size");
    let caret = rect(&world, canvas, "#move-tip-caret");
    assert_eq!(bubble[2], words[2] + 16.0, "the words and 8px either side");
    assert_eq!(bubble[3], 24.0);
    assert_eq!(bubble[1], 45.0, "5px under the control's bottom edge");
    assert!((middle(bubble) - 40.0).abs() <= 0.5, "centred: {bubble:?}");
    assert_eq!(bubble[0], bubble[0].round(), "on whole pixels");
    assert_eq!(caret[1] + caret[3], bubble[1], "on the top edge: {caret:?}");
    assert!((middle(caret) - 40.0).abs() <= 0.5, "at the middle: {caret:?}");
}

/// Words longer than the widest a hint grows stop at 260px and are elided
/// inside 6px of room either side.
#[test]
fn a_long_tooltip_stops_at_its_widest_and_elides_its_words() {
    let (mut world, canvas) = world();
    rest(&mut world, [210.0, 30.0]);
    let bubble = rect(&world, canvas, "#dock-tip");
    let words = rect(&world, canvas, "#dock-tip-text");
    assert_eq!(bubble[2], 260.0);
    assert_eq!(words[0], bubble[0] + 6.0);
    assert_eq!(words[2], bubble[2] - 12.0);
}

/// A hint written among a control's words is laid out apart from them, open
/// or closed, so the control is as wide as one with no hint.
#[test]
fn a_tooltip_takes_no_room_from_the_words_it_is_written_among() {
    let (mut world, canvas) = world();
    let plain = rect(&world, canvas, "#plain")[2];
    assert_eq!(rect(&world, canvas, "#play")[2], plain, "closed");
    rest(&mut world, [90.0, 30.0]);
    assert!(open(&world, canvas, "#play-tip"));
    assert_eq!(rect(&world, canvas, "#play")[2], plain, "open");
}

/// A hint with no room on its side stays there and is shifted into view, and
/// its caret is moved back by the shift so it still points at the control.
#[test]
fn a_tooltip_shifted_into_view_keeps_its_side_and_its_caret_on_the_control() {
    let (mut world, canvas) = world();
    rest(&mut world, [380.0, 30.0]);
    let bubble = rect(&world, canvas, "#edge-tip");
    let caret = rect(&world, canvas, "#edge-tip-caret");
    assert_eq!(bubble[0] + bubble[2], WINDOW[0] as f32, "against the right edge");
    assert!(
        (middle(caret) - 380.0).abs() <= 0.5,
        "still under the control: {caret:?}"
    );

    rest(&mut world, [210.0, 140.0]);
    let bubble = rect(&world, canvas, "#low-tip");
    assert_eq!(
        bubble[1],
        WINDOW[1] as f32 - 24.0,
        "kept below and shifted up rather than flipped above"
    );
}

/// A caret drawn off a hint's top edge slides across that edge even when the
/// hint opened to the side of its control.
#[test]
pub(crate) fn a_caret_slides_along_the_edge_it_hangs_off() {
    crate::test_support::popup_tooltip::a_caret_slides_along_the_edge_it_hangs_off();
}

/// A hint stands in front of the document without covering it: a press on
/// the control it explains reaches the control and leaves the hint up, and a
/// press away still closes the menu the hint is open over.
#[test]
fn a_tooltip_takes_no_press() {
    let (mut world, canvas) = world();
    let control = node_index(&world, canvas, "#move");
    rest(&mut world, [40.0, 30.0]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [40.0, 30.0], &["LeftButton"]);
    settle(&mut world);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, [40.0, 30.0], &[]);
    assert_eq!(
        addressed(&world, (UiEventId::Click, UiEventPhase::End)),
        vec![(canvas, control)]
    );
    settle(&mut world);
    assert!(open(&world, canvas, "#move-tip"), "a press does not close it");

    point(&mut world, [290.0, 30.0], &["RightButton"]);
    rest(&mut world, [290.0, 30.0]);
    assert!(open(&world, canvas, "#menu"));
    let item = rect(&world, canvas, "#item");
    rest(&mut world, [item[0] + 10.0, item[1] + 10.0]);
    assert!(open(&world, canvas, "#item-tip"));
    point(&mut world, [390.0, 150.0], &["LeftButton"]);
    assert!(!open(&world, canvas, "#menu"), "the hint does not hold the menu up");
}

/// A pointer holding a press is still on what it pressed: nothing it is
/// dragged across raises a hint until it lets go.
#[test]
fn a_held_press_raises_no_tooltip_on_what_it_crosses() {
    let (mut world, canvas) = world();
    rest(&mut world, [390.0, 150.0]);
    point(&mut world, [390.0, 150.0], &["LeftButton"]);
    point(&mut world, [40.0, 30.0], &["LeftButton"]);
    assert!(!open(&world, canvas, "#move-tip"));
    rest(&mut world, [40.0, 30.0]);
    assert!(open(&world, canvas, "#move-tip"), "it opens once the press lifts");
}

/// A hint its author hid has nothing to say.
#[test]
fn a_hidden_tooltip_never_opens() {
    let (mut world, canvas) = world();
    rest(&mut world, [250.0, 30.0]);
    world
        .resource_mut::<acacia_app::Time>()
        .advance_seconds_before_schedule(1.0);
    rest(&mut world, [250.0, 30.0]);
    assert!(!open(&world, canvas, "#quiet-tip"));
}

/// A hint whose words are empty has nothing to say either, and leaves the
/// hint of what it sits in to speak.
#[test]
fn a_tooltip_without_words_gives_way_to_the_one_around_it() {
    let (mut world, canvas) = world();
    rest(&mut world, [40.0, 115.0]);
    assert!(!open(&world, canvas, "#blank-tip"));
    assert!(open(&world, canvas, "#strip-tip"));
}

/// A menu raised over a hint is what is being read now: the hint goes, and
/// comes back only after the pointer has rested somewhere else.
#[test]
fn raising_a_menu_puts_the_tooltip_away() {
    let (mut world, canvas) = world();
    rest(&mut world, [290.0, 30.0]);
    assert!(open(&world, canvas, "#lid-tip"));
    point(&mut world, [290.0, 30.0], &["RightButton"]);
    rest(&mut world, [290.0, 30.0]);
    assert!(open(&world, canvas, "#menu"));
    assert!(!open(&world, canvas, "#lid-tip"));
    point(&mut world, [390.0, 150.0], &["LeftButton"]);
    rest(&mut world, [390.0, 150.0]);
    assert!(!open(&world, canvas, "#menu"));
    rest(&mut world, [290.0, 30.0]);
    assert!(open(&world, canvas, "#lid-tip"), "back after resting elsewhere");
}

/// A control with nothing but a `title`, which the runtime shows in a hint of
/// its own.
const TITLE_PAGE: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#save { position: absolute; left: 100px; top: 80px; width: 40px; height: 20px; interest-delay-start: 0s; }
</style></head><body><button id="save" title="Save the scene"></button></body></html>"#;

/// An element's `title` is shown in a hint above it once the pointer has
/// rested on it, sized by its words, and the hint goes when the pointer
/// leaves.
#[test]
fn a_title_opens_a_hint_above_the_element_it_is_written_on() {
    let (mut world, canvas) = world_with_page(TITLE_PAGE);
    let owner = node_index(&world, canvas, "#save");
    let hint = world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .and_then(|state| state.tooltip_node(owner))
        .expect("a title owns a hint");
    assert!(!up(&world, canvas, hint), "closed until the pointer rests");
    rest(&mut world, [120.0, 90.0]);
    assert!(up(&world, canvas, hint), "open once the pointer rests on the element");
    {
        let store = world.resource::<UiDocumentStore>();
        let state = store.get(canvas).unwrap();
        let bubble = acacia_ui_mount::systems::coordinates::absolute_layout_rect(
            state.view(),
            &state.layout_tree,
            &state.inline_layout,
            hint,
        )
        .expect("an open hint is laid out");
        assert!(bubble.y + bubble.height <= 80.0, "above the element: {bubble:?}");
        assert!(
            bubble.width > 0.0 && bubble.height > 0.0,
            "sized by its words: {bubble:?}"
        );
    }
    rest(&mut world, [300.0, 150.0]);
    assert!(!up(&world, canvas, hint), "gone once the pointer leaves");
}

/// A `title` left at the default `interest-delay-start` waits half a second of
/// resting before its hint opens, and the hint goes the moment the pointer
/// leaves, as the default `interest-delay-end` lets it.
#[test]
fn a_title_hint_opens_only_after_the_default_delay_and_closes_on_leave() {
    let page = TITLE_PAGE.replace(" interest-delay-start: 0s;", "");
    assert_ne!(page, TITLE_PAGE, "the page leaves the delay at its default");
    let (mut world, canvas) = world_with_page(&page);
    let owner = node_index(&world, canvas, "#save");
    let hint = world
        .resource::<UiDocumentStore>()
        .get(canvas)
        .and_then(|state| state.tooltip_node(owner))
        .expect("a title owns a hint");
    let wait = |world: &mut World, seconds: f32| {
        world
            .resource_mut::<acacia_app::Time>()
            .advance_seconds_before_schedule(seconds);
    };

    rest(&mut world, [120.0, 90.0]);
    assert!(!up(&world, canvas, hint), "closed the moment the pointer arrives");
    wait(&mut world, 0.45);
    rest(&mut world, [120.0, 90.0]);
    assert!(!up(&world, canvas, hint), "still closed before the default delay");
    wait(&mut world, 0.1);
    rest(&mut world, [120.0, 90.0]);
    assert!(up(&world, canvas, hint), "open once the default delay has passed");

    rest(&mut world, [300.0, 150.0]);
    assert!(!up(&world, canvas, hint), "gone once the pointer leaves");
}

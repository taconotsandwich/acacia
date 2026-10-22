// Composing with an input method. A preedit is text the platform still holds:
// it is displayed in place of what it will replace, it is never in the value a
// consumer reads, and it is nothing the history can step through. Only the
// commit is an edit, and it is one edit however many characters it carries.

use acacia_window::WindowTextEvent;
use acacia_window::{
    TextInputClaim, TextInputOwner, WindowCandidateArea, WindowCommand, WindowCommands,
};

/// A field with a box under it that takes focus from a press: a press moves
/// focus off a field only to what takes it, as in Slint.
const FIELD_AND_BOX_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; color: #ff0000; }
#away { position: absolute; left: 0; top: 40px; width: 240px; height: 40px; }
</style></head><body><input id="f" type="text"></input><div id="away" tab-index="-1"></div></body></html>"#;

/// Open or refine the composition on the focused field.
fn preedit(world: &mut World, text: &str, selection: Option<(usize, usize)>) {
    text_event_frame(
        world,
        IN_FIELD,
        [WindowTextEvent::CompositionUpdated {
            text: text.to_owned(),
            selection,
        }],
    );
}

/// The input method hands its word over.
fn commit_composition(world: &mut World, text: &str) {
    text_event_frame(
        world,
        IN_FIELD,
        [WindowTextEvent::Committed(text.to_owned())],
    );
}

/// The text the field is displaying: its preedit while composing, its value
/// otherwise. Reads the shape the last paint made, which is what was on screen.
fn displayed_text(world: &World, entity: acacia_core::Entity, input: u32) -> String {
    canvas(world, entity)
        .shaped_text_keys
        .get(&input)
        .map(|key| key.text.clone())
        .unwrap_or_default()
}

/// Every candidate area this world has asked its window for, in order. `None`
/// is an answer of its own: nothing is composing anywhere.
fn candidate_areas(world: &World) -> Vec<Option<WindowCandidateArea>> {
    world
        .resource::<WindowCommands>()
        .queue
        .iter()
        .filter_map(|command| match command {
            WindowCommand::SetImeCandidateArea { area, .. } => Some(*area),
            _ => None,
        })
        .collect()
}

/// Do what the window backend does with the commands a frame queued: record
/// them as the window's state and drop them, so the next frame asks only for
/// what changed.
fn apply_window_commands(world: &mut World) {
    let queued = {
        let commands = world.resource_mut::<WindowCommands>();
        std::mem::take(&mut commands.queue)
    };
    let state = world.resource_mut::<WindowState>();
    for command in queued {
        match command {
            WindowCommand::SetTextInputEnabled { enabled, .. } => {
                state.text_input_enabled = enabled;
            }
            WindowCommand::SetImeCandidateArea { area, .. } => state.ime_candidate_area = area,
            _ => {}
        }
    }
}

/// Paint the canvas, then run one input frame against that paint, which is what
/// the field's caret geometry is read from.
fn paint_then_route(world: &mut World) {
    placeholder_frame(world);
    key_frame(world, IN_FIELD, &[]);
}

#[test]
fn a_preedit_is_outside_the_value_and_outside_the_history() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "ab");
    preedit(&mut world, "にほ", Some((3, 6)));
    assert_eq!(
        field_text(&world, entity, input),
        "ab",
        "uncommitted text belongs to the input method, not to the field"
    );

    undo(&mut world);
    assert_eq!(
        field_text(&world, entity, input),
        "ab",
        "a step back cannot reach into a composition that has committed nothing"
    );
    assert!(
        canvas(&world, entity).composition().is_some(),
        "and it does not end the composition either"
    );

    placeholder_frame(&mut world);
    assert_eq!(displayed_text(&world, entity, input), "abにほ");
}

#[test]
fn a_committed_composition_is_one_edit_to_take_back() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "ab");
    preedit(&mut world, "にほん", None);
    commit_composition(&mut world, "日本");
    assert_eq!(field_text(&world, entity, input), "ab日本");
    assert!(canvas(&world, entity).composition().is_none());

    undo(&mut world);
    assert_eq!(
        field_text(&world, entity, input),
        "ab",
        "the word the input method made is one thing to take back"
    );

    redo(&mut world);
    assert_eq!(field_text(&world, entity, input), "ab日本");
}

#[test]
fn a_composition_displays_in_place_of_the_text_it_replaces() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcd");
    select_all(&mut world);
    preedit(&mut world, "に", None);
    placeholder_frame(&mut world);
    assert_eq!(
        displayed_text(&world, entity, input),
        "に",
        "the preedit stands where the selected text was"
    );
    assert_eq!(
        field_text(&world, entity, input),
        "abcd",
        "which the field still holds until the composition commits"
    );

    commit_composition(&mut world, "日");
    assert_eq!(field_text(&world, entity, input), "日");

    undo(&mut world);
    assert_eq!(field_text(&world, entity, input), "abcd");
    assert_eq!(
        canvas(&world, entity).selection().range(),
        0.."abcd".len(),
        "what a composition replaced is selected again when it is put back"
    );
}

#[test]
fn focus_leaving_a_field_drops_the_preedit_it_never_committed() {
    let (mut world, entity, input) = field_holding(FIELD_AND_BOX_DOC, "ab");
    let away = node_index(&world, entity, "#away");
    preedit(&mut world, "にほ", None);

    pointer_frame(&mut world, [20.0, 60.0], &["LeftButton"]);
    {
        let state = canvas(&world, entity);
        assert_eq!(state.focused_node, Some(away));
        assert!(
            state.composition().is_none(),
            "a field that is no longer being typed into holds no preedit"
        );
    }
    assert_eq!(field_text(&world, entity, input), "ab");
    placeholder_frame(&mut world);
    assert_eq!(displayed_text(&world, entity, input), "ab");
}

#[test]
fn a_cancelled_composition_puts_the_display_back() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "ab");
    preedit(&mut world, "にほ", None);
    placeholder_frame(&mut world);
    assert_eq!(displayed_text(&world, entity, input), "abにほ");

    text_event_frame(&mut world, IN_FIELD, [WindowTextEvent::CompositionEnded]);
    placeholder_frame(&mut world);
    assert!(canvas(&world, entity).composition().is_none());
    assert_eq!(
        displayed_text(&world, entity, input),
        "ab",
        "a cancelled composition leaves the value it was composing into alone"
    );
    assert_eq!(field_text(&world, entity, input), "ab");
}

#[test]
fn a_preedit_underlines_itself_and_highlights_the_clause_it_is_converting() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "");
    preedit(&mut world, "nihon", Some((2, 5)));
    placeholder_frame(&mut world);

    let rects = control_rects(&world, entity, input);
    assert_eq!(
        rects.len(),
        3,
        "a highlight for the clause, an underline for the preedit, and the caret"
    );
    let [highlight, underline, caret] = [rects[0], rects[1], rects[2]];
    assert!(
        highlight.position[0] > underline.position[0],
        "the clause starts inside the preedit, not at its start"
    );
    assert!(
        (highlight.position[0] + highlight.size[0] - caret.position[0]).abs() < 0.5,
        "the caret stands at the end of the clause the input method selected"
    );
    assert!(
        underline.size[0] > highlight.size[0],
        "the underline runs the whole preedit, which is longer than the clause"
    );
    assert!(
        highlight.color[3] > 0.0 && highlight.color[3] < 1.0,
        "the glyphs have to read through the highlight"
    );
    assert_eq!(
        underline.size[1], 1.0,
        "an underline is a rule, not a block"
    );
    assert_eq!(
        underline.position[1],
        caret.position[1] + caret.size[1] - 2.0,
        "it sits at the foot of the line the preedit stands in"
    );
}

#[test]
fn the_candidate_window_stands_at_the_caret_the_field_paints() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abc");
    paint_then_route(&mut world);
    let caret = *control_rects(&world, entity, input)
        .last()
        .expect("a focused field paints a caret");
    let area = candidate_areas(&world)
        .last()
        .copied()
        .flatten()
        .expect("a focused field says where the platform composes");
    assert!((area.x - caret.position[0]).abs() < 0.5);
    assert!((area.y - caret.position[1]).abs() < 0.5);
    assert!((area.height - caret.size[1]).abs() < 0.5);

    preedit(&mut world, "nihon", None);
    paint_then_route(&mut world);
    let composing = candidate_areas(&world)
        .last()
        .copied()
        .flatten()
        .expect("an area while composing");
    assert!(
        composing.x > area.x,
        "the candidate window follows the caret into the preedit"
    );
    let caret = *control_rects(&world, entity, input)
        .last()
        .expect("a composing field paints a caret");
    assert!((composing.x - caret.position[0]).abs() < 0.5);
}

#[test]
fn a_window_is_told_where_to_compose_only_when_that_changes() {
    let (mut world, _entity, _input) = field_holding(FIELD_AND_BOX_DOC, "abc");
    paint_then_route(&mut world);
    assert!(candidate_areas(&world).last().copied().flatten().is_some());

    apply_window_commands(&mut world);
    paint_then_route(&mut world);
    assert!(
        candidate_areas(&world).is_empty(),
        "a window already standing in the right place is not told again"
    );

    pointer_frame(&mut world, [20.0, 60.0], &["LeftButton"]);
    assert_eq!(
        candidate_areas(&world).last(),
        Some(&None),
        "a field that is gone hands the position back rather than leaving a stale caret"
    );
}

/// The press that focuses a field turns its window's text input on in that
/// same frame, so whatever runs after input reads a window taking text; the
/// press that takes focus away turns it off as soon. The platform is told
/// once, by the command the frame queued.
#[test]
fn press_on_field_enables_text_input_before_update() {
    let (mut world, _entity) = input_canvas(FIELD_AND_BOX_DOC, 300, 100);
    drive_window_pointer(&mut world, IN_FIELD, &["LeftButton"]);
    ui_input_system(&mut world);
    assert!(
        world.resource::<WindowState>().text_input_enabled,
        "the frame the field takes focus in reads the window taking text"
    );
    let told: Vec<bool> = world
        .resource::<WindowCommands>()
        .queue
        .iter()
        .filter_map(|command| match command {
            WindowCommand::SetTextInputEnabled { enabled, .. } => Some(*enabled),
            _ => None,
        })
        .collect();
    assert_eq!(told, [true], "the platform is told once");

    pointer_frame(&mut world, IN_FIELD, &[]);
    drive_window_pointer(&mut world, [20.0, 60.0], &["LeftButton"]);
    ui_input_system(&mut world);
    assert!(
        !world.resource::<WindowState>().text_input_enabled,
        "the frame focus leaves the field in reads the window taking no text"
    );
}

/// A game's text session holds the window's text input on its own: a field
/// that takes focus and loses it again hands the input method back to the
/// game, composing where the game asked, instead of turning it off.
#[test]
fn game_session_survives_a_ui_field_losing_focus() {
    let (mut world, _entity) = input_canvas(FIELD_AND_BOX_DOC, 300, 100);
    let window = world.resource::<WindowState>().id;
    let chat = WindowCandidateArea {
        x: 8.0,
        y: 70.0,
        width: 2.0,
        height: 20.0,
    };
    acacia_window::claim_text_input(
        &mut world,
        window,
        TextInputOwner::Game,
        Some(TextInputClaim {
            candidate_area: Some(chat),
        }),
    );
    apply_window_commands(&mut world);

    pointer_frame(&mut world, IN_FIELD, &["LeftButton"]);
    pointer_frame(&mut world, IN_FIELD, &[]);
    apply_window_commands(&mut world);
    assert!(world.resource::<WindowState>().text_input_enabled);

    pointer_frame(&mut world, [20.0, 60.0], &["LeftButton"]);
    let turned_off = world.resource::<WindowCommands>().queue.iter().any(|command| {
        matches!(
            command,
            WindowCommand::SetTextInputEnabled { enabled: false, .. }
        )
    });
    assert!(!turned_off, "the field losing focus does not end the game's text input");
    apply_window_commands(&mut world);
    let state = world.resource::<WindowState>();
    assert!(state.text_input_enabled, "the game's session still holds text input");
    assert_eq!(
        state.ime_candidate_area,
        Some(chat),
        "and the platform composes where the game asked again"
    );
}

#[test]
fn the_candidate_area_is_measured_in_the_windows_own_pixels() {
    let (mut world, entity) = input_canvas_scaled(SELECTION_DOC, 600, 200, 2.0);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, IN_FIELD, &["LeftButton"]);
    pointer_frame(&mut world, IN_FIELD, &[]);
    type_frame(&mut world, IN_FIELD, "abc");
    key_frame(&mut world, IN_FIELD, &[]);
    paint_then_route(&mut world);

    let caret = *control_rects(&world, entity, input)
        .last()
        .expect("a focused field paints a caret");
    let area = candidate_areas(&world)
        .last()
        .copied()
        .flatten()
        .expect("a focused field says where the platform composes");
    assert!(
        (area.x - caret.position[0] * 2.0).abs() < 0.5,
        "the caret is laid out in logical units and the platform is told physical ones"
    );
    assert!((area.height - caret.size[1] * 2.0).abs() < 0.5);
}

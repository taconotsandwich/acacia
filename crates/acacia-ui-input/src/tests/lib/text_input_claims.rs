//! The UI's claim on a window's text input follows the focused field in every
//! frame a script changes it, whether or not the window reports any input.

use acacia_core::WindowId;
use acacia_input_core::raw::TextInputPurpose;
use acacia_ui_mount::test_support::systems::keyed::{fill, focus_key};
use acacia_window::{TextInputClaim, TextInputClaims, TextInputOwner, WindowCommand, WindowCommands};

use super::*;

const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
    html, body { margin: 0; padding: 0; width: 300px; height: 200px; }
    button, input { display: block; width: 200px; height: 30px; }
</style></head><body><div id="form"><input id="name"><input id="mail" type="email"></div>
<button id="play">Play</button></body></html>"#;

type ClaimSystem = fn(&mut World);

/// The two systems that state the claim: the one that routes input and the
/// one that follows layout. No window reports any input here.
const STATED_BY: [(&str, ClaimSystem); 2] = [
    ("ui_input_system", step_ui_input),
    ("publish_ui_context_claims", publish_ui_context_claims),
];

fn claim(world: &World, window: WindowId) -> Option<TextInputClaim> {
    world
        .get_resource::<TextInputClaims>()
        .and_then(|claims| claims.get(window, TextInputOwner::UI))
}

/// The claim a focused `selector` makes, on a window of scale 1.
fn claim_of(world: &World, page: Entity, selector: &str, purpose: TextInputPurpose) -> Option<TextInputClaim> {
    let field = node_index(world, page, selector);
    let caret = controls::text_input_caret_rect(world, &canvas(world, page), field);
    Some(TextInputClaim {
        candidate_area: Some(caret.expect("a laid out field has a caret")),
        purpose,
    })
}

/// End the frame a script changed the page in: the page is laid out, and the
/// UI states its claims.
fn end_frame(world: &mut World) {
    settle_documents(world);
    publish_ui_context_claims(world);
}

/// The page with `selector` focused and claimed.
fn page_on(selector: &str) -> (World, Entity) {
    let (mut world, page) = input_canvas(PAGE, 300, 200);
    forms::focus(&mut world, page, selector);
    end_frame(&mut world);
    assert!(
        claim(&world, PRIMARY_WINDOW_ID).is_some(),
        "{selector} takes the window's text"
    );
    (world, page)
}

fn blur(world: &mut World, page: Entity) {
    with_canvas_mut(world, page, |world, state| {
        acacia_ui_mount::clear_presentation_focus(world, state, None, page);
    });
}

#[test]
fn the_claim_follows_focus_a_script_moves() {
    for (by, state_claims) in STATED_BY {
        let (mut world, page) = input_canvas(PAGE, 300, 200);
        for (selector, purpose) in [("#name", TextInputPurpose::Text), ("#mail", TextInputPurpose::Email)] {
            forms::focus(&mut world, page, selector);
            state_claims(&mut world);
            assert_eq!(
                claim(&world, PRIMARY_WINDOW_ID),
                claim_of(&world, page, selector, purpose),
                "{by}: the UI claims text for the {selector} a script focused"
            );
            assert!(world.resource::<WindowState>().text_input_enabled);
        }

        forms::focus(&mut world, page, "#play");
        state_claims(&mut world);
        assert_eq!(claim(&world, PRIMARY_WINDOW_ID), None, "{by}: a button takes no text");

        forms::focus(&mut world, page, "#name");
        state_claims(&mut world);
        blur(&mut world, page);
        state_claims(&mut world);
        assert_eq!(
            claim(&world, PRIMARY_WINDOW_ID),
            None,
            "{by}: a blurred field takes no text"
        );
        assert!(!world.resource::<WindowState>().text_input_enabled);
    }
}

#[test]
fn the_claim_follows_the_kind_and_place_of_the_focused_field() {
    let (mut world, page) = page_on("#name");
    let write = |world: &mut World, selector: &str, name: &str, value: &str| {
        let node = node_index(world, page, selector);
        with_canvas_mut(world, page, |world, state| {
            state.set_value_slot(world, node, name, value)
        });
    };
    write(&mut world, "#name", "type", "password");
    end_frame(&mut world);
    assert_eq!(
        claim(&world, PRIMARY_WINDOW_ID),
        claim_of(&world, page, "#name", TextInputPurpose::Password),
        "the claim asks for the text the field now takes"
    );

    let before = claim(&world, PRIMARY_WINDOW_ID).unwrap().candidate_area.unwrap();
    let form = node_index(&world, page, "#form");
    with_canvas_mut(&mut world, page, |world, state| {
        acacia_ui_mount::dom::style::set_inline_style_property(world, state, form, "margin-top", "50px").unwrap();
    });
    end_frame(&mut world);
    assert_eq!(
        claim(&world, PRIMARY_WINDOW_ID).unwrap().candidate_area,
        Some(acacia_core::engine::rect(
            before.x(),
            before.y() + 50.0,
            before.width(),
            before.height()
        )),
        "and composes where the field moved to"
    );

    for (selector, name, value) in [
        ("#name", "type", "checkbox"),
        ("#name", "disabled", "true"),
        ("#form", "inert", ""),
    ] {
        let (mut world, page) = page_on("#name");
        let node = node_index(&world, page, selector);
        with_canvas_mut(&mut world, page, |world, state| {
            state.set_value_slot(world, node, name, value)
        });
        end_frame(&mut world);
        assert_eq!(
            claim(&world, PRIMARY_WINDOW_ID),
            None,
            "a field takes no text once {name}=\"{value}\" is written on {selector}"
        );
    }
}

#[test]
fn a_field_that_goes_away_releases_the_claim() {
    let rows = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
acacia-list-view { width: 200px; height: 100px; }
input { width: 160px; height: 20px; }
</style><template name="row"><div id="row" acacia-item-key="$key" style="height: 20px"><input id="field"></div>
</template></head><body>
<acacia-list-view id="list" acacia-items="rows" acacia-item-template="row"></acacia-list-view></body></html>"#;
    let (mut world, page) = input_canvas(rows, 300, 200);
    with_canvas_mut(&mut world, page, |world, state| fill(world, state, 2));
    settle_documents(&mut world);
    with_canvas_mut(&mut world, page, |world, state| {
        focus_key(world, state, page, 1, "field");
    });
    end_frame(&mut world);
    assert!(
        claim(&world, PRIMARY_WINDOW_ID).is_some(),
        "the row's field takes the window's text"
    );
    with_canvas_mut(&mut world, page, |world, state| fill(world, state, 0));
    end_frame(&mut world);
    assert_eq!(claim(&world, PRIMARY_WINDOW_ID), None, "the field is gone with its row");
}

#[test]
fn a_canvas_that_leaves_a_window_releases_its_claim() {
    for (by, state_claims) in STATED_BY {
        let (mut world, page, other) = two_window_input_world(PAGE, PAGE);
        forms::focus(&mut world, page, "#name");
        state_claims(&mut world);
        assert!(claim(&world, PRIMARY_WINDOW_ID).is_some(), "{by}");

        world
            .resource_mut::<UIDocumentStore>()
            .get_mut(page)
            .unwrap()
            .target_window = SECOND_WINDOW;
        settle_documents(&mut world);
        state_claims(&mut world);
        assert_eq!(
            claim(&world, PRIMARY_WINDOW_ID),
            None,
            "{by}: the window the canvas left takes no text"
        );
        assert!(claim(&world, SECOND_WINDOW).is_some(), "{by}: the one it moved to does");

        assert!(UIDocumentStore::unmount(&mut world, page));
        assert!(UIDocumentStore::unmount(&mut world, other));
        state_claims(&mut world);
        assert_eq!(
            claim(&world, SECOND_WINDOW),
            None,
            "{by}: a window without a canvas takes no text"
        );
        let windows = world.resource::<acacia_window::Windows>();
        assert!(
            [PRIMARY_WINDOW_ID, SECOND_WINDOW]
                .iter()
                .all(|&id| !windows.get(id).unwrap().text_input_enabled)
        );
    }
}

#[test]
fn an_unchanged_field_asks_the_window_nothing_more() {
    let (mut world, page) = page_on("#name");
    let held = claim(&world, PRIMARY_WINDOW_ID);
    world.resource_mut::<WindowCommands>().queue.clear();
    for _ in 0..2 {
        step_ui_input(&mut world);
        end_frame(&mut world);
    }
    let asked: Vec<_> = world
        .resource::<WindowCommands>()
        .queue
        .iter()
        .filter(|command| {
            matches!(
                command,
                WindowCommand::SetTextInputEnabled { .. }
                    | WindowCommand::SetTextInputPurpose { .. }
                    | WindowCommand::SetImeCandidateArea { .. }
            )
        })
        .cloned()
        .collect();
    assert_eq!(asked, [], "a window already told is not told again");
    assert_eq!(claim(&world, PRIMARY_WINDOW_ID), held);
    assert_eq!(held, claim_of(&world, page, "#name", TextInputPurpose::Text));
}

/// The on-screen keyboard takes focus from the field it types for and gives
/// it back as it closes, and the claim goes with the focus.
#[test]
fn the_on_screen_keyboard_holds_the_claim_off_its_field() {
    let (mut world, page) = page_on("#name");
    let field = node_index(&world, page, "#name");
    crate::osk::open_for_field(&mut world, PRIMARY_WINDOW_ID, page, field, TextInputPurpose::Text);
    end_frame(&mut world);
    assert_eq!(
        claim(&world, PRIMARY_WINDOW_ID),
        None,
        "no input method types under the keyboard"
    );

    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "done");
    end_frame(&mut world);
    assert_eq!(
        claim(&world, PRIMARY_WINDOW_ID),
        claim_of(&world, page, "#name", TextInputPurpose::Text),
        "the field takes text again"
    );
}

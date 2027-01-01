//! What a file input holds (HTML §4.10.5.1.18), the value and face it shows
//! for it, the dialog its activation asks for and its button, the
//! `::file-selector-button` box laid out before its own run.

use std::path::PathBuf;

use acacia_ui_api::UICommandError;

use crate::ecs_dom::UIWorldViews;
use crate::systems::controls::file::{self, FileDialog};
use crate::systems::controls::{ControlKind, control_kind, form, picker};
use crate::test_support::systems::{canvas, input_canvas, node_index, settle_documents, with_canvas_mut};
use acacia_ui_style::{LengthPercentage, PseudoElement};

const PAGE: &str = r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 600px; height: 200px; }
#styled::file-selector-button { color: #ff0000; font-size: 30px; border-width: 0; }
#styled::before { content: "never"; }
</style></head><body>
<form id="form">
<input type="File" id="one" accept=".PNG, image/*">
<input type="file" id="many" multiple accept=".txt,text/plain">
<input type="file" id="styled">
<input type="color" id="color" value="#336699">
<input type="date" id="date" value="2024-05-17">
<input type="text" id="text">
</form>
</body></html>"##;

fn paths(names: &[&str]) -> Vec<PathBuf> {
    names
        .iter()
        .map(|name| PathBuf::from("/home/user").join(name))
        .collect()
}

#[test]
fn a_file_input_holds_what_was_chosen_and_reads_its_value_as_html_does() {
    let (mut world, canvas) = input_canvas(PAGE, 600, 200);
    let [one, many, styled, text] = ["#one", "#many", "#styled", "#text"].map(|id| node_index(&world, canvas, id));
    with_canvas_mut(&mut world, canvas, |world, state| {
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert_eq!(
                control_kind(view, one),
                Some(ControlKind::File),
                "the type is ASCII case-insensitive"
            );
            assert!(file::is_file(view, many) && !file::is_file(view, text));
            assert_eq!(file::value(view, one), "");
            assert_eq!(view.text(one), Some("No file chosen"));
            assert_eq!(file::button_label(view, one), "Choose File");
            assert_eq!(file::button_label(view, many), "Choose Files");
            assert!(
                !picker::picks_for(view, one),
                "the window's dialog picks, not the engine's popup"
            );

            let images = file::accepted_extensions(view, one);
            assert_eq!(
                &images[..3],
                ["png", "apng", "avif"],
                "each token in order, without repeats"
            );
            assert_eq!(images.iter().filter(|extension| *extension == "png").count(), 1);
            assert!(images.contains(&"webp".to_owned()));
            assert!(
                file::accepted_extensions(view, many).is_empty(),
                "a MIME type with no extensions offers every file rather than refuse one it accepts"
            );
            assert!(file::accepted_extensions(view, styled).is_empty());
        }

        assert!(file::choose(world, state, one, paths(&["a.png", "b.png"])));
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert_eq!(
                file::files(view, one),
                paths(&["a.png"]),
                "without `multiple`, one file"
            );
            assert_eq!(file::value(view, one), "C:\\fakepath\\a.png");
            assert_eq!(view.text(one), Some("a.png"));
        }
        assert!(
            !file::choose(world, state, one, paths(&["a.png"])),
            "the same file changes nothing"
        );

        assert!(file::choose(world, state, many, paths(&["x.txt", "y.txt"])));
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert_eq!(file::files(view, many), paths(&["x.txt", "y.txt"]));
            assert_eq!(
                file::value(view, many),
                "C:\\fakepath\\x.txt",
                "the first file names the value"
            );
            assert_eq!(view.text(many), Some("2 files"));
        }
        assert!(
            !file::choose(world, state, text, paths(&["a.png"])),
            "only a file input holds files"
        );

        assert_eq!(
            file::set_value(world, state, many, "C:\\fakepath\\z.txt"),
            Err(UICommandError::WrongValueKind)
        );
        assert_eq!(
            file::files(UIWorldViews::new(world).tree(state), many).len(),
            2,
            "a refused write keeps the files"
        );
        assert_eq!(
            file::set_value(world, state, many, ""),
            Ok(true),
            "the empty string empties it"
        );
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert_eq!(file::value(view, many), "");
            assert_eq!(view.text(many), Some("No file chosen"));
        }
        assert_eq!(file::set_value(world, state, many, ""), Ok(false));
    });
}

#[test]
fn its_type_and_multiple_attribute_change_what_it_shows() {
    let (mut world, canvas) = input_canvas(PAGE, 600, 200);
    let [one, text] = ["#one", "#text"].map(|id| node_index(&world, canvas, id));
    with_canvas_mut(&mut world, canvas, |world, state| {
        assert!(file::choose(world, state, one, paths(&["a.png"])));
        state.set_value_slot(world, one, "multiple", "");
        let views = UIWorldViews::new(world);
        let view = views.tree(state);
        assert_eq!(file::button_label(view, one), "Choose Files");
        assert_eq!(view.text(one), Some("a.png"), "and keeps its file");
    });
    settle_documents(&mut world);
    assert_eq!(button(&world, canvas, one).content.text(), Some("Choose Files"));

    with_canvas_mut(&mut world, canvas, |world, state| {
        state.set_value_slot(world, one, "type", "text");
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert_eq!(control_kind(view, one), Some(ControlKind::TextInput));
            assert!(file::files(view, one).is_empty(), "a text field lets the files go");
            assert_eq!(view.text(one), None, "and the face");
        }

        state.set_value_slot(world, text, "type", "file");
        assert_eq!(UIWorldViews::new(world).tree(state).text(text), Some("No file chosen"));
    });
    settle_documents(&mut world);
    assert_eq!(button(&world, canvas, text).content.text(), Some("Choose File"));
    assert!(
        self::canvas(&world, canvas)
            .inline_layout
            .inline_pseudo_style(one, PseudoElement::Before)
            .is_none(),
        "a text field has no button"
    );
}

#[test]
fn activating_asks_for_one_dialog_at_a_time() {
    let (mut world, canvas) = input_canvas(PAGE, 600, 200);
    let [one, many, text] = ["#one", "#many", "#text"].map(|id| node_index(&world, canvas, id));
    with_canvas_mut(&mut world, canvas, |world, state| {
        assert_eq!(file::dialog(state), None);
        assert!(!file::request_dialog(world, state, text));
        assert!(file::request_dialog(world, state, one));
        assert_eq!(file::dialog(state), Some((one, FileDialog::Wanted)));
        assert!(
            !file::request_dialog(world, state, many),
            "the canvas waits for the one it asked for"
        );
        file::set_dialog(state, None);
        assert!(file::request_dialog(world, state, many));
        assert_eq!(file::dialog(state), Some((many, FileDialog::Wanted)));
    });
}

#[test]
fn a_form_reset_empties_a_file_input_and_puts_back_a_picked_value() {
    let (mut world, canvas) = input_canvas(PAGE, 600, 200);
    let [form_node, many, color, date] = ["#form", "#many", "#color", "#date"].map(|id| node_index(&world, canvas, id));
    with_canvas_mut(&mut world, canvas, |world, state| {
        assert!(file::choose(world, state, many, paths(&["x.txt"])));
        assert!(picker::set_value(world, state, color, "#ffffff"));
        assert!(picker::set_value(world, state, date, "2025-01-02"));

        assert!(form::reset(world, state, form_node));
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert!(file::files(view, many).is_empty());
            assert_eq!(picker::value(view, color), "#336699");
            assert_eq!(picker::value(view, date), "2024-05-17");
            assert_eq!(view.text(date), Some("2024-05-17"));
        }
        assert!(
            !form::reset(world, state, form_node),
            "a form already as written does not change"
        );
    });
}

/// The style `input`'s button was laid out in.
fn button(
    world: &acacia_ecs::World,
    canvas_entity: acacia_core::Entity,
    input: acacia_core::Entity,
) -> acacia_ui_style::ComputedStyle {
    canvas(world, canvas_entity)
        .inline_layout
        .inline_pseudo_style(input, PseudoElement::Before)
        .expect("a file input lays its button out before its own run")
        .clone()
}

#[test]
fn its_button_is_a_box_before_its_own_run_styled_by_file_selector_button() {
    let (mut world, canvas_entity) = input_canvas(PAGE, 600, 200);
    let [one, styled] = ["#one", "#styled"].map(|id| node_index(&world, canvas_entity, id));
    settle_documents(&mut world);
    let plain = button(&world, canvas_entity, one);
    assert_eq!(plain.content.text(), Some("Choose File"));
    assert_eq!(plain.background_color.r(), 239.0 / 255.0, "the user-agent button grey");
    assert_eq!(plain.border_width.left, LengthPercentage::Px(1.0));
    assert_eq!(
        plain.font_size,
        canvas(&world, canvas_entity).style(&world, one).font_size,
        "in the input's font"
    );

    let red = button(&world, canvas_entity, styled);
    assert_eq!(
        red.content.text(),
        Some("Choose File"),
        "an input's own `::before` is not drawn"
    );
    assert_eq!(
        (red.color.r(), red.color.g()),
        (1.0, 0.0),
        "a rule colours the button's own text"
    );
    assert_eq!(red.font_size, 30.0, "and sizes it");
    assert_eq!(red.border_width.left, LengthPercentage::Px(0.0));
    assert_eq!(
        red.background_color, plain.background_color,
        "over the user-agent defaults"
    );

    let state = canvas(&world, canvas_entity);
    let [plain_box, red_box] =
        [one, styled].map(|input| state.inline_layout.generated_fragments(input, PseudoElement::Before)[0]);
    assert!(
        plain_box.width() > 40.0 && plain_box.x() == 0.0,
        "the button starts the face: {plain_box:?}"
    );
    assert!(red_box.height() > plain_box.height(), "its own font decides its box");
    let face = state
        .shaped_text(&world, one)
        .expect("the button and the run shape together");
    assert!(face.width > plain_box.width(), "and the files follow the button");
}

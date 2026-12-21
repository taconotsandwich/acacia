//! What a form's buttons are, what Enter in one of its fields submits, and
//! what resetting it restores (HTML §4.10.6, §4.10.21).

use crate::UIDocumentStore;
use crate::ecs_dom::UIWorldViews;
use crate::systems::controls::form::{self, ImplicitSubmission};
use crate::test_support::systems::{navigation_world, with_canvas_mut};

const PAGE: &str = r#"<!DOCTYPE html><html><body>
<form id="signin">
  <input id="name" value="ada">
  <input id="secret" type="password">
  <button id="go">Go</button>
  <button id="clear" type="reset">Clear</button>
  <button id="plain" type="button">Plain</button>
  <input id="send" type="submit">
  <input id="RESET" type="RESET">
</form>
<form id="search"><input id="query"><input id="pick" type="checkbox"></form>
<form id="pair"><input id="first"><input id="second"></form>
<form id="locked">
  <input id="locked-field"><button id="off" disabled>Off</button><button id="later">Later</button>
</form>
<form id="settings">
  <input id="on" type="checkbox" checked>
  <input id="off-box" type="checkbox">
  <input id="a" type="radio" name="g" checked>
  <input id="b" type="radio" name="g">
  <input id="level" type="range" value="30">
  <input id="mid" type="range" min="0" max="10">
  <input id="label" value="first">
  <textarea id="notes">one
two</textarea>
</form>
<button id="outside">Outside</button>
</body></html>"#;

#[test]
fn a_button_submits_unless_its_type_says_reset_or_button() {
    let (world, canvas) = navigation_world(PAGE);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let views = UIWorldViews::new(&world);
    let view = views.tree(state);
    let id = |selector: &str| state.find_authored_node(&world, selector).expect(selector);
    for (selector, submits, resets) in [
        ("go", true, false),
        ("clear", false, true),
        ("plain", false, false),
        ("send", true, false),
        ("RESET", false, true),
        ("name", false, false),
        ("outside", true, false),
    ] {
        assert_eq!(form::is_submit_button(view, id(selector)), submits, "{selector}");
        assert_eq!(form::is_reset_button(view, id(selector)), resets, "{selector}");
    }
    assert_eq!(form::owner(view, id("go")), Some(id("signin")));
    assert_eq!(form::owner(view, id("outside")), None);
}

/// HTML §4.10.21.2: Enter activates the form's first submit button; a form
/// with none submits itself when the field is its only one that blocks
/// implicit submission; a disabled default button submits nothing.
#[test]
fn enter_submits_through_the_default_button_or_a_lone_field() {
    let (world, canvas) = navigation_world(PAGE);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let views = UIWorldViews::new(&world);
    let view = views.tree(state);
    let id = |selector: &str| state.find_authored_node(&world, selector).expect(selector);
    assert_eq!(
        form::implicit_submission(view, id("secret")),
        Some(ImplicitSubmission::Activate(id("go")))
    );
    assert_eq!(
        form::implicit_submission(view, id("query")),
        Some(ImplicitSubmission::Submit(id("search"))),
        "a checkbox does not block implicit submission"
    );
    assert_eq!(form::implicit_submission(view, id("first")), None);
    assert_eq!(form::implicit_submission(view, id("locked-field")), None);
}

/// HTML §4.10.21.4: a reset puts every control back as it was written.
#[test]
fn a_reset_restores_what_each_control_was_written_with() {
    let (mut world, canvas) = navigation_world(PAGE);
    with_canvas_mut(&mut world, canvas, |world, state| {
        let id = |world: &acacia_ecs::World, state: &crate::mounted::MountedUIInstance, selector: &str| {
            state.find_authored_node(world, selector).expect(selector)
        };
        let [on, off, a, b, level, mid, label, notes, settings] =
            ["on", "off-box", "a", "b", "level", "mid", "label", "notes", "settings"]
                .map(|selector| id(world, state, selector));
        crate::systems::controls::set_checked(world, state, on, false);
        crate::systems::controls::set_checked(world, state, off, true);
        crate::systems::controls::set_checked(world, state, b, true);
        crate::systems::controls::set_control_value(world, state, level, 80.0);
        crate::systems::controls::set_control_value(world, state, mid, 2.0);
        for (field, typed) in [(label, "second"), (notes, "three")] {
            state.write_text_slot(world, field, typed).unwrap();
        }
        assert!(!state.is_checked(world, a));

        assert!(form::reset(world, state, settings));
        assert_eq!(
            [on, off, a, b].map(|toggle| state.is_checked(world, toggle)),
            [true, false, true, false]
        );
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert_eq!(crate::systems::controls::control_value(view, level), 30.0);
            assert_eq!(crate::systems::controls::control_value(view, mid), 5.0);
        }
        assert_eq!(state.direct_text_content(world, label).as_deref(), Some("first"));
        assert_eq!(state.direct_text_content(world, notes).as_deref(), Some("one\ntwo"));
        assert!(
            !form::reset(world, state, settings),
            "a form already as written does not change"
        );
    });
}

/// HTML §4.10.18.3: a `form` attribute names a control's form wherever the
/// control is written, and names none when no `<form>` has that id; a form's
/// default button, radio groups and reset follow the owner it gives.
#[test]
fn a_form_attribute_names_the_form_a_control_belongs_to() {
    let page = r#"<!DOCTYPE html><html><body>
<form id="left">
  <input id="inside" value="i"><input id="away" form="right" value="a">
  <input id="lost" form="nowhere"><input id="not-a-form" form="note">
</form>
<p id="note">Note</p>
<form id="right"><input id="kept"></form>
<input id="out" form="left" value="o">
<input id="r1" type="radio" name="g" form="right" checked>
<input id="r2" type="radio" name="g" form="right">
<input id="r3" type="radio" name="g">
<button id="send" form="right">Send</button>
</body></html>"#;
    let (mut world, canvas) = navigation_world(page);
    with_canvas_mut(&mut world, canvas, |world, state| {
        let id = |world: &acacia_ecs::World, state: &crate::mounted::MountedUIInstance, selector: &str| {
            state.find_authored_node(world, selector).expect(selector)
        };
        let [left, right, inside, away, lost, not_a_form, kept, out, r1, r2, r3, send] = [
            "left",
            "right",
            "inside",
            "away",
            "lost",
            "not-a-form",
            "kept",
            "out",
            "r1",
            "r2",
            "r3",
            "send",
        ]
        .map(|selector| id(world, state, selector));
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert_eq!(form::owner(view, inside), Some(left));
            assert_eq!(form::owner(view, away), Some(right));
            assert_eq!(form::owner(view, out), Some(left));
            assert_eq!(form::owner(view, lost), None, "an id no element has names no form");
            assert_eq!(
                form::owner(view, not_a_form),
                None,
                "an id of something else names no form"
            );
            assert_eq!(
                form::implicit_submission(view, kept),
                Some(ImplicitSubmission::Activate(send)),
                "the default button may stand outside its form"
            );
        }

        assert!(crate::systems::controls::set_checked(world, state, r2, true));
        assert!(
            !state.is_checked(world, r1),
            "radios a form attribute joins are one group"
        );
        assert!(crate::systems::controls::set_checked(world, state, r3, true));
        assert!(
            state.is_checked(world, r2),
            "a radio with no form owner is in a group of its own"
        );

        for (field, typed) in [(inside, "x"), (away, "y"), (out, "z")] {
            state.write_text_slot(world, field, typed).unwrap();
        }
        assert!(form::reset(world, state, left));
        assert_eq!(state.direct_text_content(world, inside).as_deref(), Some("i"));
        assert_eq!(state.direct_text_content(world, out).as_deref(), Some("o"));
        assert_eq!(
            state.direct_text_content(world, away).as_deref(),
            Some("y"),
            "a control another form owns is not reset"
        );
    });
}

/// HTML §4.10.21.4: a reset gives every select back the options written
/// `selected`, and a single select written without one its first enabled
/// option.
#[test]
fn a_reset_restores_each_select_to_its_default_selection() {
    use crate::systems::controls::select;
    let page = r#"<!DOCTYPE html><html><body><form id="f">
<select id="size"><option id="s">S</option><option id="m" selected>M</option><option id="l">L</option></select>
<select id="plain">
  <option id="off" disabled>Off</option><option id="first">First</option><option id="second">Second</option>
</select>
<select id="many" multiple>
  <option id="x" selected>X</option><option id="y">Y</option><option id="z" selected>Z</option>
</select>
</form></body></html>"#;
    let (mut world, canvas) = navigation_world(page);
    with_canvas_mut(&mut world, canvas, |world, state| {
        let id = |world: &acacia_ecs::World, state: &crate::mounted::MountedUIInstance, selector: &str| {
            state.find_authored_node(world, selector).expect(selector)
        };
        let [f, size, plain, many, m, l, first, second, x, y, z] =
            ["f", "size", "plain", "many", "m", "l", "first", "second", "x", "y", "z"]
                .map(|selector| id(world, state, selector));
        let chosen =
            |world: &acacia_ecs::World, state: &crate::mounted::MountedUIInstance, select: acacia_core::Entity| {
                let views = UIWorldViews::new(world);
                let view = views.tree(state);
                select::options(view, select)
                    .into_iter()
                    .filter(|&option| view.is_selected(option))
                    .collect::<Vec<_>>()
            };
        let defaults = [(size, vec![m]), (plain, vec![first]), (many, vec![x, z])];
        for (select, default) in &defaults {
            assert_eq!(
                &chosen(world, state, *select),
                default,
                "a select mounts with its default"
            );
        }
        for (select, option) in [(size, l), (plain, second), (many, x), (many, y)] {
            assert!(select::choose(world, state, select, option));
        }
        assert_eq!(chosen(world, state, many), [y, z]);

        assert!(form::reset(world, state, f));
        for (select, default) in &defaults {
            assert_eq!(&chosen(world, state, *select), default, "a reset restores the default");
        }
        assert!(
            !form::reset(world, state, f),
            "selects already at their default do not change"
        );
    });
}

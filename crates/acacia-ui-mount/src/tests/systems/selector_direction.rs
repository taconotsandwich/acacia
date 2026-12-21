//! `:dir()` and `:lang()` on a mounted document: the directionality HTML
//! defines, found in the live text of `dir=auto` elements, and the content
//! language, both kept current as attributes and text change.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_text::Direction;
use acacia_ui_api::{UICollectionFieldId, UICollectionId};
use acacia_ui_style::MediaEnvironment;

use crate::mounted::{MountedUIInstance, UICollectionRecord, UISelectionKey};
use crate::systems::layout::ui_layout_system;
use crate::systems::popup::ui_popup_state_system;
use crate::systems::style::{resolve_styles_for_canvas, ui_style_resolution_system};
use crate::systems::text::ui_text_shaping_system;
use crate::systems::ui_frame_context_system;
use crate::test_support::systems::{canvas, input_canvas, node_index, resolved, with_canvas_mut};
use crate::test_support::{Work, take};
use crate::{UIBindingValue, replace_presentation_collection};

fn node(world: &World, state: &MountedUIInstance, selector: &str) -> Entity {
    state.query_selector(world, selector).unwrap()
}

/// Resolve what changed and hand back the nodes that were restyled.
fn restyle(world: &mut World, state: &mut MountedUIInstance) -> Vec<Entity> {
    take();
    resolve_styles_for_canvas(world, state, MediaEnvironment::default(), 0.0);
    take()
        .into_iter()
        .filter_map(|work| match work {
            Work::Style(node) => Some(node),
            _ => None,
        })
        .collect()
}

fn opacity(world: &World, state: &MountedUIInstance, selector: &str) -> f32 {
    state.style(world, node(world, state, selector)).opacity
}

fn direction(world: &World, state: &MountedUIInstance, selector: &str) -> Direction {
    state.style(world, node(world, state, selector)).direction
}

/// Selectors 4 §7.2: a `lang` written at runtime reaches the `:lang()` rules
/// of the element and the elements under it, and no one else is restyled.
#[test]
fn a_lang_written_live_restyles_the_lang_readers_under_it() {
    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
          :lang(fr) { opacity: 0.5; }
          p:lang(de) { opacity: 0.25; }
          #unknown:lang("") { opacity: 0.75; }
        </style></head><body lang="en">
          <div id="outer"><p id="para"><span id="word"></span></p></div>
          <div id="unknown"></div>
          <div id="other"></div>
        </body></html>"#,
    );
    assert_eq!(opacity(&world, &state, "#para"), 1.0);
    assert_eq!(opacity(&world, &state, "#unknown"), 1.0);

    let outer = node(&world, &state, "#outer");
    assert!(state.set_value_slot(&mut world, outer, "lang", "FR-ca"));
    let restyled = restyle(&mut world, &mut state);
    assert_eq!(
        [opacity(&world, &state, "#para"), opacity(&world, &state, "#word")],
        [0.5, 0.5]
    );
    assert!(!restyled.contains(&node(&world, &state, "#other")), "{restyled:?}");

    assert!(state.set_value_slot(&mut world, outer, "lang", "de-Latn-CH"));
    restyle(&mut world, &mut state);
    assert_eq!(
        [opacity(&world, &state, "#para"), opacity(&world, &state, "#word")],
        [0.25, 1.0]
    );

    let unknown = node(&world, &state, "#unknown");
    assert!(state.set_value_slot(&mut world, unknown, "lang", ""));
    restyle(&mut world, &mut state);
    assert_eq!(
        opacity(&world, &state, "#unknown"),
        0.75,
        "lang=\"\" is the unknown language"
    );
}

/// HTML "the directionality": a `dir` written at runtime gives the element and
/// the elements under it their direction, which `:dir()` matches and layout
/// reads as `direction`; a `dir` naming no direction takes the parent's.
#[test]
fn a_dir_written_live_restyles_the_dir_readers_under_it() {
    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
          p:dir(rtl) { opacity: 0.5; }
        </style></head><body>
          <div id="outer"><p id="para">abc</p></div>
          <p id="other">abc</p>
        </body></html>"#,
    );
    assert_eq!(
        (opacity(&world, &state, "#para"), direction(&world, &state, "#para")),
        (1.0, Direction::Ltr)
    );

    let outer = node(&world, &state, "#outer");
    assert!(state.set_value_slot(&mut world, outer, "dir", "RTL"));
    let restyled = restyle(&mut world, &mut state);
    assert_eq!(
        (opacity(&world, &state, "#para"), direction(&world, &state, "#para")),
        (0.5, Direction::Rtl)
    );
    assert!(!restyled.contains(&node(&world, &state, "#other")), "{restyled:?}");

    let para = node(&world, &state, "#para");
    assert!(state.set_value_slot(&mut world, para, "dir", "sideways"));
    restyle(&mut world, &mut state);
    assert_eq!(
        (opacity(&world, &state, "#para"), direction(&world, &state, "#para")),
        (0.5, Direction::Rtl)
    );

    assert!(state.set_value_slot(&mut world, para, "dir", "ltr"));
    restyle(&mut world, &mut state);
    assert_eq!(
        (opacity(&world, &state, "#para"), direction(&world, &state, "#para")),
        (1.0, Direction::Ltr)
    );
}

/// HTML "auto directionality": `dir=auto` takes the direction of the first
/// strong character of the element's text, leaving out the text of a
/// `textarea`, of an element with a `dir` of its own and a text field's value;
/// a text field takes its value's.
#[test]
fn dir_auto_takes_the_direction_of_its_text() {
    let (world, state) = resolved(
        "<!DOCTYPE html><html><head><style>
          :dir(rtl) { opacity: 0.5; }
        </style></head><body dir=\"ltr\">
          <p id=\"hebrew\" dir=\"auto\">12 \u{05d0}\u{05d1} abc</p>
          <p id=\"latin\" dir=\"AUTO\">abc \u{05d0}</p>
          <p id=\"empty\" dir=\"auto\">12</p>
          <div id=\"nested\" dir=\"auto\"><span><b>\u{0627}</b></span>abc</div>
          <div id=\"skipping\" dir=\"auto\"><span dir=\"ltr\">\u{05d0}</span><span dir=\"rtl\">x</span><span \
           dir=\"auto\">\u{05d0}</span><textarea>\u{05d0}</textarea><input value=\"\u{05d0}\">abc</div>
          <input id=\"field\" dir=\"auto\" value=\"\u{05d0}\">
          <textarea id=\"area\" dir=\"auto\">\u{05d0}</textarea>
          <p id=\"plain\">\u{05d0}</p>
        </body></html>",
    );
    for (selector, expected) in [
        ("#hebrew", Direction::Rtl),
        ("#latin", Direction::Ltr),
        ("#empty", Direction::Ltr),
        ("#nested", Direction::Rtl),
        ("#skipping", Direction::Ltr),
        ("#field", Direction::Rtl),
        ("#area", Direction::Rtl),
        ("#plain", Direction::Ltr),
    ] {
        assert_eq!(direction(&world, &state, selector), expected, "{selector}");
        let matched = if expected == Direction::Rtl { 0.5 } else { 1.0 };
        assert_eq!(opacity(&world, &state, selector), matched, "{selector} :dir(rtl)");
    }
    assert_eq!(
        state.style(&world, node(&world, &state, "#hebrew")).unicode_bidi,
        acacia_text::UnicodeBidi::Plaintext,
        "each paragraph of dir=auto text still finds its own direction"
    );
}

/// A text edit inside a `dir=auto` element that flips its direction restyles
/// the element and the elements under it that read `:dir()`; one that leaves
/// the direction as it was restyles none of them, and one inside an element
/// with a `dir` of its own does not even ask.
#[test]
fn a_text_edit_restyles_dir_readers_only_when_it_flips_the_direction() {
    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
          span:dir(rtl) { opacity: 0.5; }
        </style></head><body>
          <p id="auto" dir="auto"><span id="word">abc</span><span id="reader"></span><span
            id="own" dir="ltr">xyz</span></p>
          <p id="other"><span id="outside"></span></p>
        </body></html>"#,
    );
    let [auto, word, reader, own, outside] =
        ["#auto", "#word", "#reader", "#own", "#outside"].map(|query| node(&world, &state, query));
    assert_eq!(
        (direction(&world, &state, "#auto"), opacity(&world, &state, "#reader")),
        (Direction::Ltr, 1.0)
    );

    assert!(state.write_text_slot(&mut world, word, "\u{05d0}\u{05d1}").unwrap());
    let restyled = restyle(&mut world, &mut state);
    assert_eq!(
        (direction(&world, &state, "#auto"), opacity(&world, &state, "#reader")),
        (Direction::Rtl, 0.5)
    );
    assert_eq!(direction(&world, &state, "#reader"), Direction::Rtl);
    for restyled_node in [auto, reader] {
        assert!(restyled.contains(&restyled_node), "{restyled_node:?} in {restyled:?}");
    }
    assert!(!restyled.contains(&outside), "{restyled:?}");

    assert!(state.write_text_slot(&mut world, word, "\u{05d2} abc").unwrap());
    take();
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    let work = take();
    assert!(
        work.contains(&Work::StructuralProbe(auto)),
        "the dir=auto element is asked again: {work:?}"
    );
    for unchanged in [auto, word, reader] {
        assert!(!work.contains(&Work::Style(unchanged)), "{unchanged:?} in {work:?}");
    }

    assert!(state.write_text_slot(&mut world, own, "\u{05d3}").unwrap());
    take();
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    let work = take();
    assert!(!work.contains(&Work::StructuralProbe(auto)), "{work:?}");

    assert!(state.write_text_slot(&mut world, word, "abc").unwrap());
    restyle(&mut world, &mut state);
    assert_eq!(
        (direction(&world, &state, "#auto"), opacity(&world, &state, "#reader")),
        (Direction::Ltr, 1.0)
    );
}

/// A `dir` written on an element inside a `dir=auto` element takes that
/// element's text out of the text the direction is found in, and a value
/// typed into a `dir=auto` field, or written to its `value`, gives the field
/// its direction.
#[test]
fn a_descendant_dir_and_a_field_value_flip_the_automatic_direction() {
    let (mut world, mut state) = resolved(
        "<!DOCTYPE html><html><body>
          <p id=\"auto\" dir=\"auto\"><span id=\"inner\">\u{05d0}</span>abc</p>
          <input id=\"field\" dir=\"auto\" value=\"abc\">
          <input id=\"written\" dir=\"auto\" value=\"abc\">
        </body></html>",
    );
    assert_eq!(direction(&world, &state, "#auto"), Direction::Rtl);
    assert_eq!(direction(&world, &state, "#field"), Direction::Ltr);

    let inner = node(&world, &state, "#inner");
    assert!(state.set_value_slot(&mut world, inner, "dir", "rtl"));
    restyle(&mut world, &mut state);
    assert_eq!(direction(&world, &state, "#auto"), Direction::Ltr);

    let field = node(&world, &state, "#field");
    assert!(state.write_text_slot(&mut world, field, "\u{05d0}").unwrap());
    restyle(&mut world, &mut state);
    assert_eq!(direction(&world, &state, "#field"), Direction::Rtl);

    let written = node(&world, &state, "#written");
    assert!(state.set_value_slot(&mut world, written, "value", "\u{05d0}"));
    restyle(&mut world, &mut state);
    assert_eq!(direction(&world, &state, "#written"), Direction::Rtl);
}

/// The records a `dir=auto` list projects are text inside it, so the list
/// takes the direction of the first one holding a strong character, and keeps
/// it current as records arrive, leave and are rebound to its copies. A
/// record whose label is the template's own text writes nothing, so what the
/// list learns then comes from the copy moving, not from a text write.
#[test]
fn projected_records_give_a_dir_auto_list_its_direction() {
    let markup = concat!(
        "<!DOCTYPE html><html><head><template name=\"row\">",
        "<div class=\"row\" acacia-item-key=\"$key\" acacia-bind-text=\"$item.label\">\u{05d0}</div>",
        "</template></head><body>",
        "<div id=\"list\" dir=\"auto\" acacia-items=\"items\" acacia-item-template=\"row\"></div>",
        "</body></html>",
    );
    let label = UICollectionFieldId::from_name("label");
    let record = |id: i64, text: &str| {
        UICollectionRecord::new(
            UISelectionKey::Integer(id),
            vec![(label, UIBindingValue::text(text.to_owned()))],
        )
    };
    let (mut world, entity) = input_canvas(markup, 400, 200);
    let list = node_index(&world, entity, "#list");
    let project = |world: &mut World, records: Vec<UICollectionRecord>| {
        with_canvas_mut(world, entity, |world, state| {
            replace_presentation_collection(world, state, UICollectionId::from_name("items"), records).unwrap();
        });
        ui_frame_context_system(world);
        ui_popup_state_system(world);
        ui_style_resolution_system(world);
        ui_layout_system(world);
        ui_text_shaping_system(world);
        canvas(world, entity).style(world, list).direction
    };

    assert_eq!(project(&mut world, vec![record(1, "12")]), Direction::Ltr);
    assert_eq!(
        project(&mut world, vec![record(2, "\u{05d0}")]),
        Direction::Rtl,
        "a record is rebound to the copy that showed another"
    );
    assert_eq!(project(&mut world, vec![record(3, "12")]), Direction::Ltr);
    assert_eq!(
        project(&mut world, vec![record(3, "12"), record(4, "\u{05d0}")]),
        Direction::Rtl,
        "a record arrives"
    );
    assert_eq!(
        project(&mut world, vec![record(3, "12")]),
        Direction::Ltr,
        "a record leaves"
    );
}

/// A runtime text override on a `dir=auto` element is its text, so replacing
/// one override with another that reads the other way flips its direction.
#[test]
fn a_runtime_text_override_flips_the_automatic_direction() {
    let (mut world, mut state) = resolved(r#"<!DOCTYPE html><html><body><p id="auto" dir="auto"></p></body></html>"#);
    let auto = node(&world, &state, "#auto");
    for (text, expected) in [
        ("abc", Direction::Ltr),
        ("\u{05d0}", Direction::Rtl),
        ("12", Direction::Ltr),
    ] {
        assert!(state.set_runtime_text_slot(&mut world, auto, Some(text)));
        restyle(&mut world, &mut state);
        assert_eq!(direction(&world, &state, "#auto"), expected, "{text:?}");
    }
}

/// The internal nodes no author wrote are not text: neither a `title`'s hint
/// nor the summary a `details` shows when it has none, and neither is the
/// value typed into a field inside a `dir=auto` element, nor a checkbox's
/// `value`.
#[test]
fn hints_default_summaries_and_typed_values_are_not_text_around_them() {
    let (mut world, mut state) = resolved(
        "<!DOCTYPE html><html dir=\"auto\"><body>
          <p title=\"\u{05d0}\">12</p>
          <details id=\"details\" dir=\"auto\"><p>\u{05d0}</p></details>
          <div id=\"holder\" dir=\"auto\"><input id=\"inside\"><input id=\"check\" type=\"checkbox\">abc</div>
        </body></html>",
    );
    assert_eq!(direction(&world, &state, "html"), Direction::Ltr, "a title's hint");
    assert_eq!(
        direction(&world, &state, "#details"),
        Direction::Rtl,
        "a default summary"
    );

    let [holder, inside] = ["#holder", "#inside"].map(|query| node(&world, &state, query));
    assert!(state.write_text_slot(&mut world, inside, "\u{05d0}").unwrap());
    take();
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    let work = take();
    assert!(!work.contains(&Work::StructuralProbe(holder)), "{work:?}");
    assert_eq!(direction(&world, &state, "#holder"), Direction::Ltr, "a typed value");

    let check = node(&world, &state, "#check");
    assert!(state.set_value_slot(&mut world, check, "value", "\u{05d0}"));
    take();
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    let work = take();
    assert!(
        !work.contains(&Work::StructuralProbe(holder)),
        "a checkbox's value: {work:?}"
    );
}

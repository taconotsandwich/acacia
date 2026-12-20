//! `:dir()` and `:lang()` on a mounted document: the directionality HTML
//! defines, found in the live text of `dir=auto` elements, and the content
//! language, both kept current as attributes and text change.

use acacia_ecs::World;
use acacia_text::Direction;
use acacia_ui_api::{UICollectionFieldId, UICollectionId};
use acacia_ui_style::MediaEnvironment;

use crate::mounted::{MountedUIInstance, UICollectionRecord, UIDocumentStore, UISelectionKey};
use crate::systems::layout::ui_layout_system;
use crate::systems::popup::ui_popup_state_system;
use crate::systems::style::{resolve_styles_for_canvas, ui_style_resolution_system};
use crate::systems::text::ui_text_shaping_system;
use crate::systems::ui_frame_context_system;
use crate::test_support::systems::{canvas, input_canvas, node_index, resolved};
use crate::test_support::{Work, take};
use crate::{UIBindingValue, replace_presentation_collection};

fn node(state: &MountedUIInstance, selector: &str) -> u32 {
    state.dom().query_selector(selector).unwrap()
}

/// Resolve what changed and hand back the nodes that were restyled.
fn restyle(state: &mut MountedUIInstance) -> Vec<u32> {
    take();
    resolve_styles_for_canvas(state, MediaEnvironment::default(), 0.0);
    take()
        .into_iter()
        .filter_map(|work| match work {
            Work::Style(node) => Some(node),
            _ => None,
        })
        .collect()
}

fn opacity(state: &MountedUIInstance, selector: &str) -> f32 {
    state.style(node(state, selector)).opacity
}

fn direction(state: &MountedUIInstance, selector: &str) -> Direction {
    state.style(node(state, selector)).direction
}

/// Selectors 4 §7.2: a `lang` written at runtime reaches the `:lang()` rules
/// of the element and the elements under it, and no one else is restyled.
#[test]
fn a_lang_written_live_restyles_the_lang_readers_under_it() {
    let mut state = resolved(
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
    assert_eq!(opacity(&state, "#para"), 1.0);
    assert_eq!(opacity(&state, "#unknown"), 1.0);

    let outer = node(&state, "#outer");
    assert!(state.live_node_mut(outer).unwrap().set_value("lang", "FR-ca"));
    let restyled = restyle(&mut state);
    assert_eq!([opacity(&state, "#para"), opacity(&state, "#word")], [0.5, 0.5]);
    assert!(!restyled.contains(&node(&state, "#other")), "{restyled:?}");

    assert!(state.live_node_mut(outer).unwrap().set_value("lang", "de-Latn-CH"));
    restyle(&mut state);
    assert_eq!([opacity(&state, "#para"), opacity(&state, "#word")], [0.25, 1.0]);

    let unknown = node(&state, "#unknown");
    assert!(state.live_node_mut(unknown).unwrap().set_value("lang", ""));
    restyle(&mut state);
    assert_eq!(opacity(&state, "#unknown"), 0.75, "lang=\"\" is the unknown language");
}

/// HTML "the directionality": a `dir` written at runtime gives the element and
/// the elements under it their direction, which `:dir()` matches and layout
/// reads as `direction`; a `dir` naming no direction takes the parent's.
#[test]
fn a_dir_written_live_restyles_the_dir_readers_under_it() {
    let mut state = resolved(
        r#"<!DOCTYPE html><html><head><style>
          p:dir(rtl) { opacity: 0.5; }
        </style></head><body>
          <div id="outer"><p id="para">abc</p></div>
          <p id="other">abc</p>
        </body></html>"#,
    );
    assert_eq!(
        (opacity(&state, "#para"), direction(&state, "#para")),
        (1.0, Direction::Ltr)
    );

    let outer = node(&state, "#outer");
    assert!(state.live_node_mut(outer).unwrap().set_value("dir", "RTL"));
    let restyled = restyle(&mut state);
    assert_eq!(
        (opacity(&state, "#para"), direction(&state, "#para")),
        (0.5, Direction::Rtl)
    );
    assert!(!restyled.contains(&node(&state, "#other")), "{restyled:?}");

    let para = node(&state, "#para");
    assert!(state.live_node_mut(para).unwrap().set_value("dir", "sideways"));
    restyle(&mut state);
    assert_eq!(
        (opacity(&state, "#para"), direction(&state, "#para")),
        (0.5, Direction::Rtl)
    );

    assert!(state.live_node_mut(para).unwrap().set_value("dir", "ltr"));
    restyle(&mut state);
    assert_eq!(
        (opacity(&state, "#para"), direction(&state, "#para")),
        (1.0, Direction::Ltr)
    );
}

/// HTML "auto directionality": `dir=auto` takes the direction of the first
/// strong character of the element's text, leaving out the text of a
/// `textarea`, of an element with a `dir` of its own and a text field's value;
/// a text field takes its value's.
#[test]
fn dir_auto_takes_the_direction_of_its_text() {
    let state = resolved(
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
        assert_eq!(direction(&state, selector), expected, "{selector}");
        let matched = if expected == Direction::Rtl { 0.5 } else { 1.0 };
        assert_eq!(opacity(&state, selector), matched, "{selector} :dir(rtl)");
    }
    assert_eq!(
        state.style(node(&state, "#hebrew")).unicode_bidi,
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
    let mut state = resolved(
        r#"<!DOCTYPE html><html><head><style>
          span:dir(rtl) { opacity: 0.5; }
        </style></head><body>
          <p id="auto" dir="auto"><span id="word">abc</span><span id="reader"></span><span
            id="own" dir="ltr">xyz</span></p>
          <p id="other"><span id="outside"></span></p>
        </body></html>"#,
    );
    let [auto, word, reader, own, outside] =
        ["#auto", "#word", "#reader", "#own", "#outside"].map(|query| node(&state, query));
    assert_eq!(
        (direction(&state, "#auto"), opacity(&state, "#reader")),
        (Direction::Ltr, 1.0)
    );

    assert!(
        state
            .live_node_mut(word)
            .unwrap()
            .write_text("\u{05d0}\u{05d1}")
            .unwrap()
    );
    let restyled = restyle(&mut state);
    assert_eq!(
        (direction(&state, "#auto"), opacity(&state, "#reader")),
        (Direction::Rtl, 0.5)
    );
    assert_eq!(direction(&state, "#reader"), Direction::Rtl);
    for restyled_node in [auto, reader] {
        assert!(restyled.contains(&restyled_node), "{restyled_node} in {restyled:?}");
    }
    assert!(!restyled.contains(&outside), "{restyled:?}");

    assert!(state.live_node_mut(word).unwrap().write_text("\u{05d2} abc").unwrap());
    take();
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    let work = take();
    assert!(
        work.contains(&Work::StructuralProbe(auto)),
        "the dir=auto element is asked again: {work:?}"
    );
    for unchanged in [auto, word, reader] {
        assert!(!work.contains(&Work::Style(unchanged)), "{unchanged} in {work:?}");
    }

    assert!(state.live_node_mut(own).unwrap().write_text("\u{05d3}").unwrap());
    take();
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    let work = take();
    assert!(!work.contains(&Work::StructuralProbe(auto)), "{work:?}");

    assert!(state.live_node_mut(word).unwrap().write_text("abc").unwrap());
    restyle(&mut state);
    assert_eq!(
        (direction(&state, "#auto"), opacity(&state, "#reader")),
        (Direction::Ltr, 1.0)
    );
}

/// A `dir` written on an element inside a `dir=auto` element takes that
/// element's text out of the text the direction is found in, and a value
/// typed into a `dir=auto` field, or written to its `value`, gives the field
/// its direction.
#[test]
fn a_descendant_dir_and_a_field_value_flip_the_automatic_direction() {
    let mut state = resolved(
        "<!DOCTYPE html><html><body>
          <p id=\"auto\" dir=\"auto\"><span id=\"inner\">\u{05d0}</span>abc</p>
          <input id=\"field\" dir=\"auto\" value=\"abc\">
          <input id=\"written\" dir=\"auto\" value=\"abc\">
        </body></html>",
    );
    assert_eq!(direction(&state, "#auto"), Direction::Rtl);
    assert_eq!(direction(&state, "#field"), Direction::Ltr);

    let inner = node(&state, "#inner");
    assert!(state.live_node_mut(inner).unwrap().set_value("dir", "rtl"));
    restyle(&mut state);
    assert_eq!(direction(&state, "#auto"), Direction::Ltr);

    let field = node(&state, "#field");
    assert!(state.live_node_mut(field).unwrap().write_text("\u{05d0}").unwrap());
    restyle(&mut state);
    assert_eq!(direction(&state, "#field"), Direction::Rtl);

    let written = node(&state, "#written");
    assert!(state.live_node_mut(written).unwrap().set_value("value", "\u{05d0}"));
    restyle(&mut state);
    assert_eq!(direction(&state, "#written"), Direction::Rtl);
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
        let state = world.resource_mut::<UIDocumentStore>().get_mut(entity).unwrap();
        replace_presentation_collection(state, UICollectionId::from_name("items"), records).unwrap();
        ui_frame_context_system(world);
        ui_popup_state_system(world);
        ui_style_resolution_system(world);
        ui_layout_system(world);
        ui_text_shaping_system(world);
        canvas(world, entity).style(list).direction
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
    let mut state = resolved(r#"<!DOCTYPE html><html><body><p id="auto" dir="auto"></p></body></html>"#);
    let auto = node(&state, "#auto");
    for (text, expected) in [
        ("abc", Direction::Ltr),
        ("\u{05d0}", Direction::Rtl),
        ("12", Direction::Ltr),
    ] {
        assert!(state.live_node_mut(auto).unwrap().set_runtime_text(Some(text)));
        restyle(&mut state);
        assert_eq!(direction(&state, "#auto"), expected, "{text:?}");
    }
}

/// The internal nodes no author wrote are not text: neither a `title`'s hint
/// nor the summary a `details` shows when it has none, and neither is the
/// value typed into a field inside a `dir=auto` element, nor a checkbox's
/// `value`.
#[test]
fn hints_default_summaries_and_typed_values_are_not_text_around_them() {
    let mut state = resolved(
        "<!DOCTYPE html><html dir=\"auto\"><body>
          <p title=\"\u{05d0}\">12</p>
          <details id=\"details\" dir=\"auto\"><p>\u{05d0}</p></details>
          <div id=\"holder\" dir=\"auto\"><input id=\"inside\"><input id=\"check\" type=\"checkbox\">abc</div>
        </body></html>",
    );
    assert_eq!(direction(&state, "html"), Direction::Ltr, "a title's hint");
    assert_eq!(direction(&state, "#details"), Direction::Rtl, "a default summary");

    let [holder, inside] = ["#holder", "#inside"].map(|query| node(&state, query));
    assert!(state.live_node_mut(inside).unwrap().write_text("\u{05d0}").unwrap());
    take();
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    let work = take();
    assert!(!work.contains(&Work::StructuralProbe(holder)), "{work:?}");
    assert_eq!(direction(&state, "#holder"), Direction::Ltr, "a typed value");

    let check = node(&state, "#check");
    assert!(state.live_node_mut(check).unwrap().set_value("value", "\u{05d0}"));
    take();
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    let work = take();
    assert!(
        !work.contains(&Work::StructuralProbe(holder)),
        "a checkbox's value: {work:?}"
    );
}

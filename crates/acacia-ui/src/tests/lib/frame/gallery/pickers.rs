use super::*;
use acacia_ui_api::UIAuthoringEntryKind::{Attribute, PseudoElement};
use acacia_ui_api::UIBindingId;
use acacia_ui_mount::UIBindingValue;
use acacia_ui_mount::systems::controls::{file, picker};
use acacia_ui_style::LengthPercentage;
use acacia_window::WindowFileDialogs;
use std::path::PathBuf;

pub(super) const SCENARIOS: &[Scenario] = &[
    Scenario {
        assert: a_color_input_shows_its_colour_as_a_swatch_and_picks_it_in_its_picker,
        entries: &[
            (Attribute, "alpha"),
            (Attribute, "colorspace"),
            (PseudoElement, "color-swatch"),
            (PseudoElement, "-acacia-picker"),
        ],
    },
    Scenario {
        assert: a_bound_number_is_an_inputs_value_as_a_number,
        entries: &[(Attribute, "acacia-bind-value-as-number")],
    },
    Scenario {
        assert: a_file_input_asks_for_what_it_accepts_and_draws_its_button,
        entries: &[(Attribute, "accept"), (PseudoElement, "file-selector-button")],
    },
];

const INPUT: (UIEventId, UIEventPhase) = (UIEventId::Input, UIEventPhase::End);
const CHANGE: (UIEventId, UIEventPhase) = (UIEventId::Change, UIEventPhase::End);

/// The `input` and `change` events of the frame just routed, in order.
fn edits(world: &World) -> Vec<(UIEventId, UIEventPhase)> {
    frame_kinds(world)
        .into_iter()
        .filter(|kind| [INPUT, CHANGE].contains(kind))
        .collect()
}

/// Whether two linear colours are the same to within rounding.
fn near(color: [f32; 4], want: [f32; 4]) -> bool {
    color.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3)
}

/// Run the frame after input up to where its popups are laid out.
fn lay_out_popups(world: &mut World) {
    ui_popup_state_system(world);
    settle_documents(world);
    ui_popup_placement_system(world);
    settle_documents(world);
}

/// A color input serializes its value as `alpha` and `colorspace` say and
/// draws it as its `::color-swatch`. Activated, it opens a picker styled as
/// its `::-acacia-picker`, with an alpha strip only where `alpha` lets the
/// value carry alpha. An arrow picks with an `input`, keeping the alpha and
/// the colour space, and Escape puts back the colour it opened with.
fn a_color_input_shows_its_colour_as_a_swatch_and_picks_it_in_its_picker() {
    let markup = r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#wide { position: absolute; left: 20px; top: 20px; }
#plain { position: absolute; left: 20px; top: 300px; }
#wide::-acacia-picker { padding: 5px; color: #ff0000; }
#wide::color-swatch { border-radius: 4px; }
</style></head><body>
<input type="color" id="wide" alpha colorspace="display-p3" value="rgb(255 0 0 / 0.25)">
<input type="color" id="plain" value="#ff0000">
</body></html>"##;
    let (mut world, entity) = input_canvas(markup, 400, 400);
    let [wide, plain] = ["#wide", "#plain"].map(|id| node_index(&world, entity, id));
    let value = |world: &World, input: u32| picker::value(canvas(world, entity).view(), input).to_owned();
    let opened_with = "color(display-p3 0.917488 0.200287 0.138561 / 0.25)";
    assert_eq!(value(&world, wide), opened_with);
    assert_eq!(value(&world, plain), "#ff0000", "lowercase hex without either");

    ui_paint_system(&mut world);
    {
        let state = canvas(&world, entity);
        let swatch = |input: u32| {
            let parts = &state.geometry_cache.get(input).unwrap().control_parts;
            assert_eq!(parts.len(), 1, "a color input's face is its swatch");
            parts[0].clone()
        };
        let authored = swatch(wide);
        assert_eq!(authored.style.border_radius.top_left, LengthPercentage::Px(4.0));
        assert!(authored.geometry.rects.iter().any(|rect| rect.corner_radii == [4.0; 4]));
        let unstyled = swatch(plain);
        assert_eq!(unstyled.style.border_width.top, LengthPercentage::Px(1.0));
        assert!(
            unstyled
                .geometry
                .rects
                .iter()
                .any(|rect| near(rect.color, [1.0, 0.0, 0.0, 1.0])),
            "the swatch is filled with the value"
        );
    }

    click(&mut world, entity, "#wide");
    assert_eq!(picker::open_owner(&canvas(&world, entity)), Some(wide));
    lay_out_popups(&mut world);
    {
        let state = canvas(&world, entity);
        let view = state.view();
        let area = state.dom().query_selector(r#"[part="area"]"#).expect("the colour area");
        let mut host = area;
        while let Some(parent) = view.parent(host).filter(|&parent| view.is_picker_node(parent)) {
            host = parent;
        }
        assert_eq!(view.style(host).padding.top, LengthPercentage::Px(5.0));
        assert!(
            (view.style(area).color.r - 1.0).abs() < 1e-4,
            "what it holds inherits its box"
        );
        let strip = state
            .dom()
            .query_selector(r#"[part="alpha"]"#)
            .expect("the alpha strip");
        assert!(view.is_visible(strip), "`alpha` shows the alpha strip");
    }

    hold_keys(&mut world, &["ArrowLeft"]);
    assert_eq!(
        value(&world, wide),
        "color(display-p3 0.917488 0.208735 0.147736 / 0.25)",
        "a step less saturated, still in display-p3 and keeping its alpha"
    );
    assert_eq!(edits(&world), [INPUT], "a pick is committed when the picker closes");
    hold_keys(&mut world, &[]);
    tap_key(&mut world, &[], "Escape");
    assert_eq!(picker::open_owner(&canvas(&world, entity)), None);
    assert_eq!(value(&world, wide), opened_with, "Escape puts the colour back");

    click(&mut world, entity, "#plain");
    lay_out_popups(&mut world);
    {
        let state = canvas(&world, entity);
        assert_eq!(picker::open_owner(&state), Some(plain));
        let strip = state.dom().query_selector(r#"[part="alpha"]"#).unwrap();
        assert!(!state.view().is_visible(strip), "no alpha strip without `alpha`");
    }
}

/// `acacia-bind-value-as-number` writes a bound number as the input's value
/// the way its type reads one: milliseconds since 1970 as a date, a number
/// as a number. The number read back follows what the user then edits.
fn a_bound_number_is_an_inputs_value_as_a_number() {
    let markup = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
</style></head><body>
<input type="date" id="day" acacia-bind-value-as-number="when">
<input type="number" id="count" acacia-bind-value-as-number="count">
</body></html>"#;
    let (mut world, entity) = input_canvas(markup, 400, 200);
    let [day, count] = ["#day", "#count"].map(|id| node_index(&world, entity, id));
    {
        let state = world.resource_mut::<UIDocumentStore>().get_mut(entity).unwrap();
        for (name, number) in [("when", 1_715_904_000_000.0), ("count", 2.5)] {
            acacia_ui_mount::set_presentation_binding(
                state,
                UIBindingId::from_name(name),
                UIBindingValue::number(number),
            )
            .unwrap();
        }
        assert_eq!(state.value_at(day, "value"), Some("2024-05-17"));
        assert_eq!(state.value_at(count, "value"), Some("2.5"));
    }

    tab_key(&mut world);
    assert_eq!(focused(&world, entity), Some(day));
    hold_keys(&mut world, &["ArrowUp"]);
    assert_eq!(edits(&world), [INPUT, CHANGE], "the year segment steps");
    hold_keys(&mut world, &[]);
    let state = canvas(&world, entity);
    assert_eq!(state.value_at(day, "value"), Some("2025-05-17"));
    assert_eq!(
        acacia_ui_mount::presentation_value_as_number(&state, state.identify(day)),
        Ok(Some(1_747_440_000_000.0))
    );
}

/// A file input asks its window for a dialog offering the extensions its
/// `accept` names, and takes the file chosen as an `input` then a
/// `change`. Its button is its `::file-selector-button`: a box before the
/// files it holds, in the user-agent grey, whose label is drawn in the
/// colour its rule gives it.
fn a_file_input_asks_for_what_it_accepts_and_draws_its_button() {
    let markup = r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#f { position: absolute; left: 20px; top: 20px; color: #0000ff; }
#f::file-selector-button { color: #ff0000; border-radius: 5px; }
</style></head><body>
<input type="file" id="f" accept=".PNG, .jpg, .png">
</body></html>"##;
    let (mut world, entity) = input_canvas(markup, 400, 200);
    let mut dialogs = WindowFileDialogs::default();
    dialogs.set_native(true);
    world.insert_resource(dialogs);
    let input = node_index(&world, entity, "#f");

    click(&mut world, entity, "#f");
    let asked = world.resource_mut::<WindowFileDialogs>().take_requests();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].extensions, ["png", "jpg"], "lowercase, once each");
    assert!(world.resource_mut::<WindowFileDialogs>().finish(
        asked[0].window,
        asked[0].id,
        Ok(Some(vec![PathBuf::from("/scenes/level.png")]))
    ));
    route_frame(&mut world);
    assert_eq!(edits(&world), [INPUT, CHANGE]);
    {
        let state = canvas(&world, entity);
        assert_eq!(file::files(state.view(), input), [PathBuf::from("/scenes/level.png")]);
        assert_eq!(file::value(state.view(), input), "C:\\fakepath\\level.png");
        assert_eq!(state.view().text(input), Some("level.png"));
    }

    settle_documents(&mut world);
    ui_paint_system(&mut world);
    let state = canvas(&world, entity);
    let button = state
        .inline_layout
        .inline_pseudo_style(input, acacia_ui_style::PseudoElement::Before)
        .expect("the button is laid out before the files");
    assert_eq!(button.content.text(), Some("Choose File"));
    let geometry = state.geometry_cache.get(input).unwrap();
    let grey = [239.0 / 255.0, 239.0 / 255.0, 239.0 / 255.0, 1.0];
    let face = geometry
        .rects
        .iter()
        .find(|rect| near(rect.color, grey))
        .expect("the button's user-agent fill");
    assert_eq!(face.corner_radii, [5.0; 4], "under its rule's radius");
    let red: Vec<_> = geometry
        .text
        .iter()
        .filter(|glyph| near(glyph.color, [1.0, 0.0, 0.0, 1.0]))
        .collect();
    let blue: Vec<_> = geometry
        .text
        .iter()
        .filter(|glyph| near(glyph.color, [0.0, 0.0, 1.0, 1.0]))
        .collect();
    assert_eq!(red.len(), "ChooseFile".len(), "the label in the button's colour");
    assert_eq!(blue.len(), "level.png".len(), "the file in the input's");
    let right = face.position[0] + face.size[0];
    assert!(
        red.iter()
            .all(|glyph| glyph.position[0] > face.position[0] && glyph.position[0] < right)
    );
    assert!(
        blue.iter().all(|glyph| glyph.position[0] > right),
        "the file follows the button"
    );
}

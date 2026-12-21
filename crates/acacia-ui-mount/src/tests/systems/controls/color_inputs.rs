//! What a color input holds (HTML §4.10.5.1.14), the swatch its face shows,
//! and the popup it picks a colour in.

use acacia_ui_api::{UIActionModifiers, UIPopupReason};

use crate::ecs_dom::UIWorldViews;
use crate::systems::controls::color::{self, ColorGrab, ColorNudge, ColorWellMode};
use crate::systems::controls::{ControlKind, control_kind, picker};
use crate::test_support::systems::{canvas, input_canvas, node_index, settle_documents, with_canvas_mut};

const SRGB: ColorWellMode = ColorWellMode {
    alpha: false,
    display_p3: false,
};
const ALPHA: ColorWellMode = ColorWellMode {
    alpha: true,
    display_p3: false,
};
const P3: ColorWellMode = ColorWellMode {
    alpha: false,
    display_p3: true,
};
const ALPHA_P3: ColorWellMode = ColorWellMode {
    alpha: true,
    display_p3: true,
};

const PAGE: &str = r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 400px; height: 400px; }
div { height: 3px; }
</style></head><body>
<input type="color" id="plain" value="RED">
<input type="color" id="alpha" alpha value="rgb(0 0 255 / 0.25)">
<input type="color" id="empty">
<input type="color" id="wide" colorspace="Display-P3" value="#ff0000">
<div id="last"></div>
</body></html>"##;

#[test]
fn a_value_is_what_html_serializes_for_the_inputs_mode() {
    assert_eq!(color::sanitize("#FF0000", SRGB), "#ff0000");
    assert_eq!(color::sanitize("red", SRGB), "#ff0000");
    assert_eq!(color::sanitize("", SRGB), "#000000", "nothing is opaque black");
    assert_eq!(color::sanitize("not a colour", SRGB), "#000000");
    assert_eq!(color::sanitize("currentcolor", SRGB), "#000000");
    assert_eq!(
        color::sanitize("rgb(255 128 0 / 50%)", SRGB),
        "#ff8000",
        "without alpha the colour is opaque"
    );
    assert_eq!(
        color::sanitize("color(srgb 0.5 0 0)", SRGB),
        "#800000",
        "a half rounds up"
    );
    assert_eq!(
        color::sanitize("rgb(255 128 0 / 50%)", ALPHA),
        "color(srgb 1 0.501961 0 / 0.5)"
    );
    assert_eq!(
        color::sanitize("#0000ff", ALPHA),
        "color(srgb 0 0 1)",
        "an opaque alpha is left out"
    );
    assert_eq!(
        color::sanitize("#ff0000", P3),
        "color(display-p3 0.917488 0.200287 0.138561)"
    );
    assert_eq!(
        color::sanitize("color(display-p3 1 0 0)", SRGB),
        "#ff0000",
        "clipped into sRGB"
    );
    assert_eq!(
        color::sanitize("color(display-p3 1 0 0)", P3),
        "color(display-p3 1 0 0)"
    );
    assert_eq!(
        color::sanitize("color(display-p3 1 0 0 / 0.25)", ALPHA_P3),
        "color(display-p3 1 0 0 / 0.25)"
    );
    for mode in [SRGB, ALPHA, P3, ALPHA_P3] {
        for text in [
            "#123456",
            "oklch(0.7 0.3 140 / 0.3)",
            "color(display-p3 0.01234 0.5 0.9)",
            "hsl(200 50% 40%)",
        ] {
            let once = color::sanitize(text, mode);
            assert_eq!(
                color::sanitize(&once, mode),
                once,
                "{text} in {mode:?} serializes to itself"
            );
        }
    }
}

#[test]
fn a_color_input_holds_its_value_sanitized_and_serializes_it_again_when_its_mode_changes() {
    let (mut world, canvas) = input_canvas(PAGE, 400, 400);
    let [plain, alpha, empty, wide] = ["#plain", "#alpha", "#empty", "#wide"].map(|id| node_index(&world, canvas, id));
    with_canvas_mut(&mut world, canvas, |world, state| {
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert_eq!(control_kind(view, plain), Some(ControlKind::Color));
            assert_eq!(picker::value(view, plain), "#ff0000");
            assert_eq!(picker::value(view, alpha), "color(srgb 0 0 1 / 0.25)");
            assert_eq!(picker::value(view, empty), "#000000");
            assert_eq!(
                picker::value(view, wide),
                "color(display-p3 0.917488 0.200287 0.138561)",
                "the colour space keyword is matched without regard to case"
            );
        }

        assert!(state.set_value_slot(world, plain, "alpha", ""));
        assert_eq!(
            picker::value(UIWorldViews::new(world).tree(state), plain),
            "color(srgb 1 0 0)"
        );
        assert!(state.set_value_slot(world, plain, "colorspace", "display-p3"));
        assert_eq!(
            picker::value(UIWorldViews::new(world).tree(state), plain),
            "color(display-p3 0.917488 0.200287 0.138561)"
        );
        assert!(state.set_value_slot(world, alpha, "alpha", "false"));
        assert_eq!(picker::value(UIWorldViews::new(world).tree(state), alpha), "#0000ff");
        assert!(state.set_value_slot(world, alpha, "value", "lime"));
        assert_eq!(picker::value(UIWorldViews::new(world).tree(state), alpha), "#00ff00");

        assert!(picker::set_value(world, state, empty, "rgb(1 2 3)"));
        assert_eq!(picker::value(UIWorldViews::new(world).tree(state), empty), "#010203");
        assert!(picker::set_value(world, state, empty, "bogus"));
        assert_eq!(picker::value(UIWorldViews::new(world).tree(state), empty), "#000000");
        assert!(
            !picker::set_value(world, state, empty, "black"),
            "the same colour is no change"
        );
    });
}

#[test]
fn the_face_shows_the_colour_as_its_swatch() {
    let (world, canvas_entity) = input_canvas(PAGE, 400, 400);
    let [plain, empty] = ["#plain", "#empty"].map(|id| node_index(&world, canvas_entity, id));
    let state = canvas(&world, canvas_entity);
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let content = acacia_core::Rect {
        x: 2.0,
        y: 1.0,
        width: 44.0,
        height: 23.0,
    };
    let swatch = color::swatch_box(view, plain, &content, 1.0).unwrap();
    assert_eq!(swatch.layout, content);
    assert_eq!(
        swatch.style.background_color,
        acacia_core::Color::new(1.0, 0.0, 0.0, 1.0)
    );
    let plain_swatch = color::swatch_box(view, empty, &content, 1.0).unwrap();
    assert_eq!(
        plain_swatch.style.border_width.top,
        acacia_ui_style::LengthPercentage::Px(1.0),
        "a swatch nobody styled has a border"
    );
    assert_eq!(
        plain_swatch.style.background_color,
        acacia_core::Color::new(0.0, 0.0, 0.0, 1.0)
    );
}

#[test]
fn the_picker_is_one_internal_popup_styled_as_its_inputs_picker_box() {
    let (mut world, canvas) = input_canvas(PAGE, 400, 400);
    let [plain, alpha, last] = ["#plain", "#alpha", "#last"].map(|id| node_index(&world, canvas, id));
    let modifiers = UIActionModifiers::default();
    with_canvas_mut(&mut world, canvas, |world, state| {
        assert!(picker::open(world, state, None, canvas, plain, modifiers));
        assert!(picker::is_open_for(UIWorldViews::new(world).tree(state), plain));
        assert_eq!(picker::open_owner(state), Some(plain));
        assert!(
            !picker::open(world, state, None, canvas, plain, modifiers),
            "it is open already"
        );
    });
    settle_documents(&mut world);
    with_canvas_mut(&mut world, canvas, |world, state| {
        let host = state.input_picker.as_ref().unwrap().host();
        let section = state
            .input_picker
            .as_ref()
            .unwrap()
            .section(picker::PickerSection::Color)
            .to_vec();
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert!(view.is_picker_node(host));
            assert_eq!(view.parent(host), Some(state.root()));
            assert_ne!(
                state.identify(host),
                acacia_ui_api::UIElementId::NONE,
                "the popup is named while its input is"
            );
            let style = view.style(host);
            assert_eq!(style.padding.top, acacia_ui_style::LengthPercentage::Px(8.0));
            assert_eq!(style.position, acacia_ui_style::Position::Fixed);

            let body = view.parent(last).unwrap();
            let selector = format!("{} > :last-child", view.tag(state.root()));
            assert_eq!(
                state.find_all_selector(world, &selector),
                Some(vec![body]),
                "no selector counts the popup among the root's children"
            );

            let area = section[1];
            assert_eq!(picker::part_at(view, section[2]), Some((section[2], "area-thumb")));
            assert_eq!(
                view.style(area).height,
                acacia_ui_style::LengthPercentageAuto::Px(150.0),
                "the user-agent sheet styles what the popup holds, and the author's `div` rule does not"
            );
            assert!(view.is_hidden(section[5]), "no alpha strip without `alpha`");
            assert_eq!(view.text(section[7]), Some("#ff0000"));
        }

        let modifiers = UIActionModifiers::default();
        assert!(
            picker::open(world, state, None, canvas, alpha, modifiers),
            "one popup moves to the next input"
        );
        assert_eq!(picker::open_owner(state), Some(alpha));
        assert_eq!(state.input_picker.as_ref().unwrap().host(), host);
        assert!(
            !UIWorldViews::new(world).tree(state).is_hidden(section[5]),
            "`alpha` shows the alpha strip"
        );
        assert!(picker::close(
            world,
            state,
            None,
            canvas,
            UIPopupReason::Invoke,
            modifiers
        ));
        assert_eq!(picker::open_owner(state), None);
    });
}

const SHOWN_PAGE: &str = r##"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 400px; height: 400px; }
</style></head><body>
<input type="color" id="plain">
</body></html>"##;

#[test]
fn a_closed_picker_box_is_hidden_by_the_user_agent_sheet() {
    use acacia_ui_style::Display;

    let (mut world, canvas) = input_canvas(SHOWN_PAGE, 400, 400);
    let plain = node_index(&world, canvas, "#plain");
    let modifiers = UIActionModifiers::default();
    assert!(with_canvas_mut(&mut world, canvas, |world, state| {
        picker::open(world, state, None, canvas, plain, modifiers)
    }));
    settle_documents(&mut world);
    let host = with_canvas_mut(&mut world, canvas, |world, mounted| {
        let host = mounted.input_picker.as_ref().unwrap().host();
        assert_eq!(mounted.style(world, host).display, Display::Flex);
        assert!(picker::close(
            world,
            mounted,
            None,
            canvas,
            UIPopupReason::Invoke,
            modifiers
        ));
        host
    });
    settle_documents(&mut world);
    assert_eq!(self::canvas(&world, canvas).style(&world, host).display, Display::None);
}

#[test]
fn dragging_and_stepping_in_the_picker_edit_the_value_and_a_cancel_puts_it_back() {
    let (mut world, canvas) = input_canvas(PAGE, 400, 400);
    let plain = node_index(&world, canvas, "#plain");
    let modifiers = UIActionModifiers::default();
    assert!(with_canvas_mut(&mut world, canvas, |world, state| {
        picker::open(world, state, None, canvas, plain, modifiers)
    }));
    settle_documents(&mut world);
    crate::systems::popup::ui_popup_placement_system(&mut world);
    settle_documents(&mut world);
    with_canvas_mut(&mut world, canvas, |world, state| {
        let section = state
            .input_picker
            .as_ref()
            .unwrap()
            .section(picker::PickerSection::Color)
            .to_vec();
        let [area, area_thumb, hue] = [section[1], section[2], section[3]];
        {
            let views = UIWorldViews::new(world);
            let view = views.tree(state);
            assert_eq!(color::grab_at(view, area_thumb), Some(ColorGrab::Area));
            assert_eq!(color::grab_at(view, hue), Some(ColorGrab::Hue));
            assert_eq!(color::grab_at(view, section[7]), None, "the readout drags nothing");
        }

        let rect = state.layout_rect(world, area).unwrap();
        assert!(rect.width > 0.0 && rect.height > 0.0);
        // Halfway along and a quarter down: half saturation, three quarters value.
        let at = [rect.x + rect.width * 0.5, rect.y + rect.height * 0.25];
        assert!(color::press(world, state, ColorGrab::Area, at));
        assert!(color::dragging(state));
        assert_eq!(picker::value(UIWorldViews::new(world).tree(state), plain), "#bf6060");
        let hue_rect = state.layout_rect(world, hue).unwrap();
        assert!(color::press(
            world,
            state,
            ColorGrab::Hue,
            [hue_rect.x + hue_rect.width / 3.0, hue_rect.y]
        ));
        assert_eq!(
            picker::value(UIWorldViews::new(world).tree(state), plain),
            "#60bf60",
            "a third of the hue strip is green"
        );
        color::release(state);
        assert!(!color::dragging(state));
        assert!(color::nudge(world, state, ColorNudge::Value(0.25)));
        assert_eq!(picker::value(UIWorldViews::new(world).tree(state), plain), "#80ff80");
        assert!(color::nudge(world, state, ColorNudge::Hue(120.0)));
        assert_eq!(picker::value(UIWorldViews::new(world).tree(state), plain), "#8080ff");

        assert!(picker::close(
            world,
            state,
            None,
            canvas,
            UIPopupReason::Escape,
            modifiers
        ));
        assert_eq!(
            picker::value(UIWorldViews::new(world).tree(state), plain),
            "#ff0000",
            "Escape puts back the value it opened with"
        );
        assert!(
            !color::nudge(world, state, ColorNudge::Hue(10.0)),
            "a closed picker steps nothing"
        );

        assert!(picker::open(world, state, None, canvas, plain, modifiers));
        assert!(color::nudge(world, state, ColorNudge::Saturation(-1.0)));
        assert!(picker::close(
            world,
            state,
            None,
            canvas,
            UIPopupReason::ClickAway,
            modifiers
        ));
        assert_eq!(
            picker::value(UIWorldViews::new(world).tree(state), plain),
            "#ffffff",
            "any other close keeps the pick"
        );
    });
}

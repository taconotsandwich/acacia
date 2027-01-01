//! The media preferences a script sets reaching a mounted document.

use acacia_ui_style::LengthPercentageAuto;

use crate::UIMediaPreferences;
use crate::systems::style::ui_style_resolution_system;
use crate::test_support::systems::{canvas, input_canvas, node_index};

const SIZED_TEXT: &str = r#"<!DOCTYPE html><html><head><style>
    #rem { font-size: 1rem; width: 2em; }
    #px { font-size: 12px; width: 10px; }
    #calm { width: 10px; }
    @media (prefers-reduced-motion: reduce) { #calm { width: 20px; } }
    </style></head><body><p id="rem">a</p><p id="px">b</p><div id="calm"></div></body></html>"#;

#[test]
fn a_text_scale_set_after_the_first_frame_restyles_the_document() {
    let (mut world, entity) = input_canvas(SIZED_TEXT, 400, 400);
    let rem = node_index(&world, entity, "#rem");
    let px = node_index(&world, entity, "#px");
    assert_eq!(canvas(&world, entity).style(&world, rem).font_size, 16.0);

    world.insert_resource(UIMediaPreferences::default());
    world.resource_mut::<UIMediaPreferences>().set_text_scale(1.5).unwrap();
    ui_style_resolution_system(&mut world);

    let sized = |node| {
        let style = canvas(&world, entity).style(&world, node);
        (style.font_size, style.width)
    };
    assert_eq!(
        sized(rem),
        (24.0, LengthPercentageAuto::Px(48.0)),
        "`rem` and `em` follow the text scale"
    );
    assert_eq!(sized(px), (12.0, LengthPercentageAuto::Px(10.0)), "`px` sizes do not");

    world.resource_mut::<UIMediaPreferences>().reset_text_scale();
    ui_style_resolution_system(&mut world);
    assert_eq!(canvas(&world, entity).style(&world, rem).font_size, 16.0);
}

#[test]
fn reduced_motion_a_script_sets_reaches_the_cascade() {
    let (mut world, entity) = input_canvas(SIZED_TEXT, 400, 400);
    let calm = node_index(&world, entity, "#calm");
    assert_eq!(
        canvas(&world, entity).style(&world, calm).width,
        LengthPercentageAuto::Px(10.0)
    );

    world.insert_resource(UIMediaPreferences::default());
    world.resource_mut::<UIMediaPreferences>().set_reduced_motion(true);
    ui_style_resolution_system(&mut world);

    assert_eq!(
        canvas(&world, entity).style(&world, calm).width,
        LengthPercentageAuto::Px(20.0)
    );
}

#[test]
fn text_scale_grows_mounted_controls_split_view_tooltip_and_picker() {
    use acacia_ui_api::UIActionModifiers;
    use acacia_ui_style::LengthPercentage;

    use crate::ecs_dom::UIWorldViews;
    use crate::systems::controls::{picker, split};
    use crate::test_support::systems::{settle_documents, with_canvas_mut};

    const DOC: &str = r##"<!DOCTYPE html><html><head><style>
    html, body { margin: 0; padding: 0; }
    #split { width: 212px; height: 100px; }
    </style></head><body>
    <input id="chk" type="checkbox">
    <input id="rng" type="range">
    <input id="clr" type="color" value="#ff0000">
    <button id="tip" title="Hint">Save</button>
    <acacia-split-view id="split" value="0.25">
        <div id="first">one</div>
        <div id="second">two</div>
    </acacia-split-view>
    </body></html>"##;

    let (mut world, entity) = input_canvas(DOC, 600, 400);
    let [chk, rng, clr, tip, split_node, first, second] =
        ["#chk", "#rng", "#clr", "#tip", "#split", "#first", "#second"].map(|s| node_index(&world, entity, s));
    with_canvas_mut(&mut world, entity, |world, state| {
        assert!(picker::open(
            world,
            state,
            None,
            entity,
            clr,
            UIActionModifiers::default()
        ));
    });
    settle_documents(&mut world);

    world.insert_resource(UIMediaPreferences::default());
    world.resource_mut::<UIMediaPreferences>().set_text_scale(2.0).unwrap();
    settle_documents(&mut world);

    let state = canvas(&world, entity);
    let chk_rect = state.layout_rect(&world, chk).unwrap();
    assert_eq!((chk_rect.width(), chk_rect.height()), (26.0, 26.0));
    let rng_rect = state.layout_rect(&world, rng).unwrap();
    assert_eq!((rng_rect.width(), rng_rect.height()), (258.0, 32.0));
    let clr_rect = state.layout_rect(&world, clr).unwrap();
    assert_eq!((clr_rect.width(), clr_rect.height()), (100.0, 54.0));

    let hint = state.tooltip_node(&world, tip).unwrap();
    let hint_style = state.style(&world, hint);
    assert_eq!(hint_style.font_size, 24.0);
    assert_eq!(hint_style.max_width, LengthPercentageAuto::Px(520.0));

    let picker_ref = state.input_picker.as_ref().unwrap();
    let host_style = state.style(&world, picker_ref.host());
    assert_eq!(host_style.font_size, 26.0);
    assert_eq!(host_style.padding.top, LengthPercentage::Px(16.0));
    let area = picker_ref.section(picker::PickerSection::Color)[1];
    assert_eq!(state.style(&world, area).height, LengthPercentageAuto::Px(300.0));

    let first_rect = state.layout_rect(&world, first).unwrap();
    let second_rect = state.layout_rect(&world, second).unwrap();
    assert_eq!(
        first_rect.width(),
        50.0,
        "a quarter of the 200px left after the 12px gap"
    );
    assert_eq!(second_rect.width(), 150.0);
    assert_eq!(second_rect.x() - first_rect.x() - first_rect.width(), 12.0);
    let split_rect = state.layout_rect(&world, split_node).unwrap();
    let views = UIWorldViews::new(&world);
    let sep = split::separator(views.tree(&state), &state.layout_tree, split_node, split_rect).unwrap();
    assert_eq!(sep[2], 12.0, "separator width tracks the scaled gap");
}

#[test]
fn mounted_controls_tooltip_and_picker_do_not_follow_the_pages_root_font_size() {
    use acacia_ui_api::UIActionModifiers;

    use crate::systems::controls::picker;
    use crate::test_support::systems::{settle_documents, with_canvas_mut};

    const DOC: &str = r##"<!DOCTYPE html><html><head><style>
    html { font-size: 20px; }
    </style></head><body>
    <input id="chk" type="checkbox">
    <input id="clr" type="color" value="#ff0000">
    <button id="tip" title="Hint">Save</button>
    </body></html>"##;

    let (mut world, entity) = input_canvas(DOC, 600, 400);
    let [chk, clr, tip] = ["#chk", "#clr", "#tip"].map(|s| node_index(&world, entity, s));
    with_canvas_mut(&mut world, entity, |world, state| {
        assert!(picker::open(
            world,
            state,
            None,
            entity,
            clr,
            UIActionModifiers::default()
        ));
    });
    settle_documents(&mut world);
    world.insert_resource(UIMediaPreferences::default());

    for scale in [1.0f32, 2.0] {
        world
            .resource_mut::<UIMediaPreferences>()
            .set_text_scale(scale)
            .unwrap();
        settle_documents(&mut world);

        let state = canvas(&world, entity);
        let button = state.style(&world, tip).font_size;
        assert!(
            (button - 13.333_333 * scale).abs() < 1e-3,
            "button at {scale}: got {button}"
        );
        let chk_rect = state.layout_rect(&world, chk).unwrap();
        assert_eq!((chk_rect.width(), chk_rect.height()), (13.0 * scale, 13.0 * scale));

        let hint = state.tooltip_node(&world, tip).unwrap();
        assert_eq!(state.style(&world, hint).font_size, 12.0 * scale);
        let picker_ref = state.input_picker.as_ref().unwrap();
        assert_eq!(state.style(&world, picker_ref.host()).font_size, 13.0 * scale);
        let area = picker_ref.section(picker::PickerSection::Color)[1];
        assert_eq!(
            state.style(&world, area).height,
            LengthPercentageAuto::Px(150.0 * scale)
        );
    }
}

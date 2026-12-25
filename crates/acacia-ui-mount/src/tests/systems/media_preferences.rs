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

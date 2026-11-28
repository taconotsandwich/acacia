// -----------------------------------------------------------------------
// Derived scrollbars.
//
// A scrollbar is derived from the same area a wheel is routed against and is
// no part of the document. These cover what is drawn, where the thumb sits,
// what a pointer on one does, what a pointer on one is kept from doing, and
// what `scrollbar-visibility` decides.
// -----------------------------------------------------------------------

/// Report one pointer frame and route it, without repainting.
pub(in crate::systems) fn pointer_at(world: &mut World, position: [f32; 2], buttons: &[&str]) {
    drive_window_pointer(world, position, buttons);
    route_frame(world);
}

#[test]
fn a_bar_behind_a_modal_popup_is_out_of_reach_like_everything_behind_it() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#viewport { position: absolute; left: 0; top: 0; width: 100px; height: 50px; overflow: scroll; }
#content { position: absolute; left: 0; top: 0; width: 100px; height: 100px; }
#anchor { position: absolute; left: 120px; top: 0; width: 60px; height: 20px; }
#dialog { position: absolute; left: 120px; top: 100px; width: 60px; height: 30px; }
</style></head><body><div id="viewport"><div id="content"></div></div><div id="anchor"></div><div id="dialog"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let dialog = node_index(&world, entity, "#dialog");
    let anchor = node_index(&world, entity, "#anchor");
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .expect("the canvas is mounted")
        .open_popup(
            dialog,
            UiPopupAnchor::Element(anchor),
            BELOW,
            acacia_ui_mount::popup::UiPopupBehavior::modal(),
        );
    settle_documents(&mut world);
    ui_popup_placement_system(&mut world);

    // The thumb, taken hold of and dragged.
    pointer_at(&mut world, [94.0, 12.0], &["LeftButton"]);
    pointer_at(&mut world, [94.0, 17.0], &["LeftButton"]);
    assert!(
        canvas(&world, entity).scrollbar_grab.is_none(),
        "a modal popup keeps the pointer off every bar behind it"
    );
    pointer_at(&mut world, [94.0, 17.0], &[]);

    // The track, pressed.
    pointer_at(&mut world, [94.0, 40.0], &["LeftButton"]);
    pointer_at(&mut world, [94.0, 40.0], &[]);

    // The wheel, turned over the bar.
    wheel_at(&mut world, [94.0, 12.0], [0.0, -10.0]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 0.0],
        "a bar behind a modal popup is pressed, dragged and wheeled by nothing"
    );
}

#[test]
fn a_menu_open_over_a_bar_takes_the_pointer_from_it() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#viewport { position: absolute; left: 0; top: 0; width: 100px; height: 50px; overflow: scroll; }
#content { position: absolute; left: 0; top: 0; width: 100px; height: 100px; }
#anchor { position: absolute; left: 60px; top: 0; width: 20px; height: 10px; }
#menu { position: absolute; left: 0; top: 0; width: 60px; height: 30px; }
#item { width: 60px; height: 30px; }
</style></head><body><div id="viewport"><div id="content"></div></div><div id="anchor"></div><div id="menu"><div id="item"></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let menu = node_index(&world, entity, "#menu");
    let item = node_index(&world, entity, "#item");
    let anchor = node_index(&world, entity, "#anchor");
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .expect("the canvas is mounted")
        .open_popup(
            menu,
            UiPopupAnchor::Element(anchor),
            BELOW,
            acacia_ui_mount::popup::UiPopupBehavior::menu(),
        );
    settle_documents(&mut world);
    ui_popup_placement_system(&mut world);

    // The menu covers x 60..120 and y 10..40, over the thumb at x 88..100.
    pointer_at(&mut world, [94.0, 20.0], &[]);
    pointer_at(&mut world, [94.0, 20.0], &["LeftButton"]);
    {
        let state = canvas(&world, entity);
        assert!(
            state.scrollbar_grab.is_none(),
            "a bar under an open menu is out of reach where the menu covers it"
        );
        assert_eq!(
            state.hovered_node,
            Some(item),
            "the pointer is over the menu drawn on top of the bar"
        );
        assert!(
            state.popups.is_open(menu),
            "a press on the menu is no press away from it"
        );
    }
    pointer_at(&mut world, [94.0, 20.0], &[]);
    wheel_at(&mut world, [94.0, 20.0], [0.0, -10.0]);
    assert_eq!(
        offset_of(&world, entity, "#viewport"),
        [0.0, 0.0],
        "a wheel over the menu does not reach the bar beneath it"
    );

    // Beside the menu the bar is still there to be wheeled.
    wheel_at(&mut world, [94.0, 45.0], [0.0, -10.0]);
    assert_eq!(offset_of(&world, entity, "#viewport"), [0.0, 10.0]);
}

#[test]
fn nested_scroll_offsets_accumulate_independently_on_both_axes() {
    let document = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#outer { position: absolute; left: 10px; top: 20px; width: 160px; height: 140px; }
#inner { position: absolute; left: 30px; top: 40px; width: 100px; height: 80px; }
#target { position: absolute; left: 13px; top: 17px; width: 10px; height: 10px; }
</style></head><body><div id="outer"><div id="inner"><div id="target"></div></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(document, 240, 220);
    let outer = node_index(&world, entity, "#outer");
    let inner = node_index(&world, entity, "#inner");
    let target = node_index(&world, entity, "#target");

    let rect = {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).expect("canvas");
        state.nodes[outer as usize].scroll_offset = [3.0, 5.0];
        state.nodes[inner as usize].scroll_offset = [7.0, 11.0];
        super::controls::absolute_layout_rect(state, target).expect("target layout")
    };

    assert_eq!([rect.x, rect.y], [43.0, 61.0]);
}

// -----------------------------------------------------------------------
// Canonical viewport, extent and routing.
//
// A box that scrolls holds a viewport, a content extent and an offset within
// the two, and one seam derives all three. These cover what the extent is
// measured from, how far an offset may go, which box a movement reaches, and
// what `overscroll-behavior` does to a movement the box has no room for.
// -----------------------------------------------------------------------

/// A 100x50 scroll container holding whatever `content` says, on a 200x200
/// canvas, so a wheel at `[20, 20]` lands inside it.
pub(super) fn scroll_canvas(viewport_css: &str, content: &str) -> (World, acacia_core::Entity) {
    let doc = format!(
        r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
#viewport {{ position: absolute; left: 0; top: 0; width: 100px; height: 50px;
             overflow: scroll; {viewport_css} }}
div {{ position: absolute; left: 0; }}
</style></head><body><div id="viewport">{content}</div></body></html>"#
    );
    input_canvas(&doc, 200, 200)
}

fn viewport_scroll_area(world: &World, entity: acacia_core::Entity) -> super::scroll::ScrollArea {
    let viewport = node_index(world, entity, "#viewport");
    let state = canvas(world, entity);
    super::scroll::area(state.scroll_view(), viewport).unwrap()
}

#[test]
fn relayout_refreshes_the_scroll_extent() {
    let (mut world, entity) = scroll_canvas(
        "",
        "<div id='target' style='width:100px;height:80px'></div>",
    );
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [0.0, 30.0]);
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let target = state.element_handle("target").unwrap();
        crate::presentation::set_presentation_style(
            state,
            target,
            acacia_ui_style::longhand_id("height").unwrap(),
            &crate::tests::px_value(180.0),
            &[],
        )
        .unwrap();
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [0.0, 130.0]);
}

#[test]
fn changing_descendant_clipping_refreshes_the_scroll_extent() {
    let document = r#"<html><head><style>
html, body { margin:0; padding:0; width:100%; height:100%; }
#viewport { width:100px; height:50px; overflow:scroll; }
#clip { width:100px; height:20px; overflow:clip; }
#clip.open { overflow:visible; }
#leaf { width:100px; height:200px; }
</style></head><body><div id="viewport"><div id="clip"><div id="leaf"></div></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(document, 200, 200);
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [0.0, 0.0]);
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let clip = state.element_handle("clip").unwrap();
        crate::presentation::set_presentation_class(state, clip, "open", true).unwrap();
    }
    ui_style_resolution_system(&mut world);
    assert_eq!(
        viewport_scroll_area(&world, entity).limit(),
        [0.0, 150.0],
        "clipping changes are visible even before the following layout pass"
    );
}

/// The offset `selector` holds.
pub(super) fn offset_of(world: &World, entity: acacia_core::Entity, selector: &str) -> [f32; 2] {
    let node = node_index(world, entity, selector);
    canvas(world, entity).nodes[node as usize].scroll_offset
}

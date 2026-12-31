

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
pub fn scroll_canvas(viewport_css: &str, content: &str) -> (World, acacia_core::Entity) {
    let (decls, extra_rules) = if viewport_css.contains('{') {
        ("", viewport_css)
    } else {
        (viewport_css, "")
    };
    let doc = format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
#viewport {{ position: absolute; left: 0; top: 0; width: 100px; height: 50px;
             overflow: auto; {decls} }}
div {{ position: absolute; left: 0; }}
{extra_rules}
</style></head><body><div id="viewport">{content}</div></body></html>"#
    );
    input_canvas(&doc, 200, 200)
}

pub fn viewport_scroll_area(world: &World, entity: acacia_core::Entity) -> crate::systems::scroll::ScrollArea {
    let viewport = node_index(world, entity, "#viewport");
    let state = canvas(world, entity);
    let views = crate::ecs_dom::UIWorldViews::new(world);
    crate::systems::scroll::area(state.scroll_view(&views), viewport).unwrap()
}

/// The offset `selector` holds.
pub fn offset_of(world: &World, entity: acacia_core::Entity, selector: &str) -> [f32; 2] {
    let node = node_index(world, entity, selector);
    world
        .get::<crate::components::UILayoutState>(node)
        .unwrap()
        .scroll_offset()
}

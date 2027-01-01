// What an outline paints: a ring outside the border box, broken the way its
// style asks, sitting outside everything the box itself takes or clips.

/// An outline is drawn outside every edge a box has, so it takes no space and
/// moves nothing, which is the whole difference between it and a border.
#[test]
fn an_outline_takes_no_space_from_anything() {
    let row = |css: &str| {
        let html = format!(
            concat!(
                "<style>",
                "html, body {{ margin: 0; padding: 0; width: 100%; height: 100%;",
                " display: flex; }}",
                "div {{ width: 20px; height: 20px; }}",
                "#a {{ {} }}",
                "</style>",
                "<div id=\"a\"></div><div id=\"b\"></div>"
            ),
            css
        );
        let (world, entity) = input_canvas(&html, 200, 200);
        let idx = node_index(&world, entity, "#b");
        node_layout(&world, entity, idx)
    };

    let bare = row("");
    let outlined = row("outline: 6px solid red; outline-offset: 4px;");
    assert_eq!(bare.x(), outlined.x(), "the outline pushed its sibling");
    assert_eq!(bare.width(), outlined.width());
}

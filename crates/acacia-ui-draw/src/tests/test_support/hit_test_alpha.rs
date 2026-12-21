use super::*;

pub(crate) fn fading_strip_rgba8() -> Vec<u8> {
    [255, 153, 102, 0]
        .into_iter()
        .flat_map(|alpha| [0, 0, 255, alpha])
        .collect()
}

pub(crate) fn strip_doc(picture: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
#backdrop {{ position: absolute; left: 0; top: 0; width: 100px; height: 100px; }}
#picture {{ position: absolute; left: 20px; top: 20px; width: 40px; height: 40px; {picture} }}
</style></head><body><div id="backdrop"><img id="picture" src="strip.png"></div>
</body></html>"#
    )
}

pub(crate) fn masked_canvas(doc: &str) -> (World, acacia_core::Entity) {
    let (mut world, entity) = input_canvas(doc, 100, 100);
    ui_paint_system(&mut world);
    world
        .resource_mut::<acacia_ui_paint::UIImageCoverage>()
        .record_rgba8("strip.png", 4, 1, &fading_strip_rgba8());
    ui_paint_system(&mut world);
    (world, entity)
}

pub(crate) fn picked(world: &World, entity: acacia_core::Entity, points: &[[f32; 2]]) -> Vec<&'static str> {
    let state = canvas(world, entity);
    let name = |node| {
        ["#backdrop", "#picture"]
            .into_iter()
            .find(|selector| state.query_selector(world, selector) == Some(node))
            .unwrap_or("other")
    };
    points
        .iter()
        .map(|&point| hit_test_canvas_at(world, &state, point).map_or("nothing", name))
        .collect()
}

pub(crate) const TEXELS: [[f32; 2]; 4] = [[25.0, 40.0], [35.0, 40.0], [45.0, 40.0], [55.0, 40.0]];

pub fn the_pointer_passes_through_an_image_where_it_is_clearer_than_asked() {
    let (world, entity) = masked_canvas(&strip_doc("-acacia-hit-test-alpha: 0.5;"));
    assert_eq!(
        picked(&world, entity, &TEXELS),
        ["#picture", "#picture", "#backdrop", "#backdrop"],
        "1.0 and 0.6 are opaque enough, 0.4 and 0.0 are not"
    );

    let (world, entity) = masked_canvas(&strip_doc("-acacia-hit-test-alpha: 1;"));
    assert_eq!(
        picked(&world, entity, &TEXELS),
        ["#picture", "#backdrop", "#backdrop", "#backdrop"],
        "a threshold of one is met only where the picture is solid"
    );

    let (world, entity) = masked_canvas(&strip_doc(""));
    assert_eq!(
        picked(&world, entity, &TEXELS),
        ["#picture"; 4],
        "an image that asks for nothing is hit by its box"
    );
}

pub fn the_alpha_is_read_through_the_fit_and_the_transform() {
    // `contain` draws the 4 by 1 strip 40 by 10, centred: from y = 35 to 45.
    let (world, entity) = masked_canvas(&strip_doc("-acacia-hit-test-alpha: 0.5; object-fit: contain;"));
    assert_eq!(
        picked(&world, entity, &[[25.0, 30.0], [25.0, 40.0], [55.0, 40.0]]),
        ["#backdrop", "#picture", "#backdrop"],
        "the bare box above the picture, its solid end, its clear end"
    );

    // Mirrored, the solid end is drawn on the right.
    let (world, entity) = masked_canvas(&strip_doc("-acacia-hit-test-alpha: 0.5; transform: scaleX(-1);"));
    assert_eq!(
        picked(&world, entity, &TEXELS),
        ["#backdrop", "#backdrop", "#picture", "#picture"],
    );
}

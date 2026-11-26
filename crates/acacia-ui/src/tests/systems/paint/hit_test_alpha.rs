// `hit-test-alpha` lets the pointer through an image where its picture is
// clearer than a threshold. These tests pin that the alpha is the image's own,
// read at the texel drawn under the pointer -- through the fit and through the
// element's transform -- that a box the fit leaves bare is not hit, and that
// an image whose alpha is not known yet is hit by its box.

/// A 4 by 1 image whose texels are, left to right, 1.0, 0.6, 0.4 and 0.0
/// opaque.
fn fading_strip() -> acacia_image::Texture {
    acacia_image::Texture {
        width: 4,
        height: 1,
        format: acacia_image::ImageFormat::Rgba8,
        data: [255, 153, 102, 0]
            .into_iter()
            .flat_map(|alpha| [0, 0, 255, alpha])
            .collect(),
        mips: Vec::new(),
    }
}

/// A 100 by 100 backdrop with the strip drawn over it in a 40 by 40 box at
/// `(20, 20)`. `picture` is written into the image's rule.
fn strip_doc(picture: &str) -> String {
    format!(
        r#"<html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
#backdrop {{ position: absolute; left: 0; top: 0; width: 100px; height: 100px; }}
#picture {{ position: absolute; left: 20px; top: 20px; width: 40px; height: 40px; {picture} }}
</style></head><body><div id="backdrop"><img id="picture" src="strip.png"></div>
</body></html>"#
    )
}

/// The canvas for `doc` after the frames that ask for the strip's mask, build
/// it from the decoded strip the way the upload does, and hand it to the
/// canvas.
fn masked_canvas(doc: &str) -> (World, acacia_core::Entity) {
    let (mut world, entity) = input_canvas(doc, 100, 100);
    ui_paint_system(&mut world);
    world
        .resource_mut::<acacia_ui_paint::UiImageCoverage>()
        .record("strip.png", &fading_strip());
    ui_paint_system(&mut world);
    (world, entity)
}

/// What the pointer hits at each of `points`, as each one's selector.
fn picked(world: &World, entity: acacia_core::Entity, points: &[[f32; 2]]) -> Vec<&'static str> {
    let state = canvas(world, entity);
    let name = |node| {
        ["#backdrop", "#picture"]
            .into_iter()
            .find(|selector| state.dom().query_selector(selector) == Some(node))
            .unwrap_or("other")
    };
    points
        .iter()
        .map(|&point| hit_test_canvas_at(&state, point).map_or("nothing", name))
        .collect()
}

/// The middle of each of the strip's four texels where `fill` draws them.
const TEXELS: [[f32; 2]; 4] = [[25.0, 40.0], [35.0, 40.0], [45.0, 40.0], [55.0, 40.0]];

#[test]
fn the_pointer_passes_through_an_image_where_it_is_clearer_than_asked() {
    let (world, entity) = masked_canvas(&strip_doc("hit-test-alpha: 0.5;"));
    assert_eq!(
        picked(&world, entity, &TEXELS),
        ["#picture", "#picture", "#backdrop", "#backdrop"],
        "1.0 and 0.6 are opaque enough, 0.4 and 0.0 are not"
    );

    let (world, entity) = masked_canvas(&strip_doc("hit-test-alpha: 1;"));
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

#[test]
fn an_image_whose_alpha_is_not_known_yet_is_hit_by_its_box() {
    let (mut world, entity) = input_canvas(&strip_doc("hit-test-alpha: 0.5;"), 100, 100);
    ui_paint_system(&mut world);

    assert!(
        world
            .resource::<acacia_ui_paint::UiImageCoverage>()
            .is_wanted("strip.png"),
        "painting it asked for its mask"
    );
    assert_eq!(picked(&world, entity, &TEXELS[3..]), ["#picture"]);
}

#[test]
fn the_alpha_is_read_through_the_fit_and_the_transform() {
    // `contain` draws the 4 by 1 strip 40 by 10, centred: from y = 35 to 45.
    let (world, entity) = masked_canvas(&strip_doc("hit-test-alpha: 0.5; object-fit: contain;"));
    assert_eq!(
        picked(&world, entity, &[[25.0, 30.0], [25.0, 40.0], [55.0, 40.0]]),
        ["#backdrop", "#picture", "#backdrop"],
        "the bare box above the picture, its solid end, its clear end"
    );

    // Mirrored, the solid end is drawn on the right.
    let (world, entity) =
        masked_canvas(&strip_doc("hit-test-alpha: 0.5; transform: scaleX(-1);"));
    assert_eq!(
        picked(&world, entity, &TEXELS),
        ["#backdrop", "#backdrop", "#picture", "#picture"],
    );
}

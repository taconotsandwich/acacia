// -----------------------------------------------------------------------
// Replaced images: the pixels an element presents as its own content, as
// against the backdrop its background longhands paint behind them.
// -----------------------------------------------------------------------

/// Every image the frame painted, in paint order, with the source it draws
/// from and the vocabulary that will size it.
fn painted_images(
    world: &World,
) -> Vec<(
    acacia_ui_paint::UiImageSource,
    acacia_ui_paint::UiImagePlacement,
)> {
    let draw_list = world.resource::<UiDrawList>();
    let mut painted = Vec::new();
    for batch in &draw_list.batches {
        if batch.kind != BatchKind::Image {
            continue;
        }
        let Some(source) = batch.image_source.as_ref() else {
            continue;
        };
        let start = batch.instance_start as usize;
        let end = start + batch.instance_count as usize;
        for instance in &draw_list.image_instances[start..end] {
            painted.push((source.clone(), instance.placement));
        }
    }
    painted
}

fn object_layout(
    placement: acacia_ui_paint::UiImagePlacement,
) -> acacia_ui_paint::UiObjectImageLayout {
    match placement {
        acacia_ui_paint::UiImagePlacement::Object(layout) => layout,
        other => panic!("expected replaced content, found {other:?}"),
    }
}

const IMG_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#photo {
  display: flex;
  width: 100px;
  height: 60px;
  object-fit: contain;
  object-position: left top;
}
</style></head><body><img id="photo" src="photos/hero.png"></body></html>"#;

/// An `<img>` is authored, accepted by the compiler and registered by the
/// authoring surface; before this it painted nothing at all, which is the
/// accept-and-ignore the plan forbids.
#[test]
pub(in crate::systems) fn an_img_paints_the_image_its_src_names() {
    let (mut world, _entity) = input_canvas(IMG_DOC, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_images(&world);
    assert_eq!(painted.len(), 1, "one image, from the src: {painted:?}");
    assert_eq!(
        painted[0].0,
        acacia_ui_paint::UiImageSource::Asset("photos/hero.png".to_string())
    );
}

/// `object-fit` and `object-position` reach paint as the placement that will
/// size the image once its natural size is known, not as a resolved box: the
/// element's pixels have not been measured yet when geometry is emitted.
#[test]
pub(in crate::systems) fn object_fit_and_position_reach_paint_as_the_replaced_placement() {
    let (mut world, _entity) = input_canvas(IMG_DOC, 200, 200);
    ui_paint_system(&mut world);

    let layout = object_layout(painted_images(&world)[0].1);
    assert_eq!(layout.fit, acacia_ui_paint::UiObjectFit::Contain);
    assert_eq!(
        layout.position,
        [
            acacia_ui_paint::UiBackgroundPositionAxis::Offset(
                acacia_ui_paint::UiImageLength::Percent(0.0)
            ),
            acacia_ui_paint::UiBackgroundPositionAxis::Offset(
                acacia_ui_paint::UiImageLength::Percent(0.0)
            ),
        ]
    );
}

/// A document that says nothing about fitting keeps the geometry it had: the
/// initial `object-fit` is `fill`, which is the stretch every image drew
/// before fitting existed.
#[test]
fn an_img_with_no_fitting_declared_still_fills_its_box() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#photo { display: flex; width: 100px; height: 60px; }
</style></head><body><img id="photo" src="photos/hero.png"></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    let layout = object_layout(painted_images(&world)[0].1);
    assert_eq!(layout.fit, acacia_ui_paint::UiObjectFit::Fill);
}

/// An element can carry a background and replaced content at once. The
/// backdrop paints first and is fitted by the background longhands; the
/// element's own pixels paint over it and are fitted by `object-fit`.
#[test]
fn a_background_paints_under_replaced_content_and_they_are_fitted_apart() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#photo {
  display: flex;
  width: 100px;
  height: 60px;
  background-image: url("frames/mat.png");
  background-size: cover;
  object-fit: cover;
}
</style></head><body><img id="photo" src="photos/hero.png"></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_images(&world);
    assert_eq!(painted.len(), 2, "backdrop then content: {painted:?}");
    assert_eq!(
        painted[0].0,
        acacia_ui_paint::UiImageSource::Asset("frames/mat.png".to_string())
    );
    assert!(
        matches!(
            painted[0].1,
            acacia_ui_paint::UiImagePlacement::Background(_)
        ),
        "the backdrop is fitted by the background longhands: {:?}",
        painted[0].1
    );
    assert_eq!(
        painted[1].0,
        acacia_ui_paint::UiImageSource::Asset("photos/hero.png".to_string())
    );
    assert_eq!(
        object_layout(painted[1].1).fit,
        acacia_ui_paint::UiObjectFit::Cover
    );
}

/// The surface a package attaches is replaced content too, so it is fitted by
/// the same declarations an `<img>` uses. Before this it was fitted by nothing
/// at all, which is why an attached video stretched.
#[test]
pub(in crate::systems) fn an_attached_surface_is_replaced_content_and_outranks_an_authored_src() {
    let (mut world, entity) = input_canvas(IMG_DOC, 200, 200);
    let photo = node_index(&world, entity, "#photo");
    let attached = acacia_ui_paint::UiDynamicSourceId::new(
        PRIMARY_WINDOW_ID,
        acacia_ui_api::UiElementId::new(4, 1),
    );
    world
        .get_resource_mut::<UiDocumentStore>()
        .unwrap()
        .get_mut(entity)
        .unwrap()
        .set_dynamic_image_at(photo, Some(attached));

    ui_paint_system(&mut world);

    let painted = painted_images(&world);
    assert_eq!(painted.len(), 1, "the surface stands in: {painted:?}");
    assert_eq!(painted[0].0, acacia_ui_paint::UiImageSource::Dynamic(attached));
    assert_eq!(
        object_layout(painted[0].1).fit,
        acacia_ui_paint::UiObjectFit::Contain
    );
}

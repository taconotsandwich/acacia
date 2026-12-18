

/// An `<img>` is authored, accepted by the compiler and registered by the
/// authoring surface; before this it painted nothing at all, which is the
/// accept-and-ignore the plan forbids.
#[test]
pub(crate) fn an_img_paints_the_image_its_src_names() {
    crate::test_support::an_img_paints_the_image_its_src_names();
}

/// `object-fit` and `object-position` reach paint as the placement that will
/// size the image once its natural size is known, not as a resolved box: the
/// element's pixels have not been measured yet when geometry is emitted.
#[test]
pub(crate) fn object_fit_and_position_reach_paint_as_the_replaced_placement() {
    crate::test_support::object_fit_and_position_reach_paint_as_the_replaced_placement();
}

/// A document that says nothing about fitting keeps the geometry it had: the
/// initial `object-fit` is `fill`, which is the stretch every image drew
/// before fitting existed.
#[test]
fn an_img_with_no_fitting_declared_still_fills_its_box() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#photo { display: flex; width: 100px; height: 60px; }
</style></head><body><img id="photo" src="photos/hero.png"></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    let layout = object_layout(painted_images(&world)[0].1);
    assert_eq!(layout.fit, acacia_ui_api::UIObjectFit::Fill);
}

/// An element can carry a background and replaced content at once. The
/// backdrop paints first and is fitted by the background longhands; the
/// element's own pixels paint over it and are fitted by `object-fit`.
#[test]
fn a_background_paints_under_replaced_content_and_they_are_fitted_apart() {
    let doc = r#"<!DOCTYPE html><html><head><style>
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
        acacia_ui_paint::UIImageSource::Asset("frames/mat.png".to_string())
    );
    assert!(
        matches!(
            painted[0].1,
            acacia_ui_paint::UIImagePlacement::Background(_)
        ),
        "the backdrop is fitted by the background longhands: {:?}",
        painted[0].1
    );
    assert_eq!(
        painted[1].0,
        acacia_ui_paint::UIImageSource::Asset("photos/hero.png".to_string())
    );
    assert_eq!(
        object_layout(painted[1].1).fit,
        acacia_ui_api::UIObjectFit::Cover
    );
}

/// The surface a package attaches is replaced content too, so it is fitted by
/// the same declarations an `<img>` uses. Before this it was fitted by nothing
/// at all, which is why an attached video stretched.
#[test]
pub(crate) fn an_attached_surface_is_replaced_content_and_outranks_an_authored_src() {
    crate::test_support::an_attached_surface_is_replaced_content_and_outranks_an_authored_src();
}

/// An `<img>` whose content box has no width has nowhere to draw, so it asks
/// for no image quad however tall it is.
#[test]
fn an_img_with_no_content_width_paints_nothing() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#photo { display: flex; flex-shrink: 0; width: 0; height: 60px; }
</style></head><body><img id="photo" src="photos/hero.png"></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 200);
    ui_paint_system(&mut world);

    assert!(painted_images(&world).is_empty(), "{:?}", painted_images(&world));
}

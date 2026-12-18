/// An `<img>` is authored, accepted by the compiler and registered by the
/// authoring surface; before this it painted nothing at all, which is the
/// accept-and-ignore the plan forbids.
pub fn an_img_paints_the_image_its_src_names() {
    let (mut world, _entity) = input_canvas(IMG_DOC, 200, 200);
    ui_paint_system(&mut world);

    let painted = painted_images(&world);
    assert_eq!(painted.len(), 1, "one image, from the src: {painted:?}");
    assert_eq!(
        painted[0].0,
        acacia_ui_paint::UIImageSource::Asset("photos/hero.png".to_string())
    );
}

/// `object-fit` and `object-position` reach paint as the placement that will
/// size the image once its natural size is known, not as a resolved box: the
/// element's pixels have not been measured yet when geometry is emitted.
pub fn object_fit_and_position_reach_paint_as_the_replaced_placement() {
    let (mut world, _entity) = input_canvas(IMG_DOC, 200, 200);
    ui_paint_system(&mut world);

    let layout = object_layout(painted_images(&world)[0].1);
    assert_eq!(layout.fit, acacia_ui_api::UIObjectFit::Contain);
    assert_eq!(
        layout.position,
        [
            acacia_ui_paint::UIBackgroundPositionAxis::Offset(
                acacia_ui_paint::UIImageLength::Percent(0.0)
            ),
            acacia_ui_paint::UIBackgroundPositionAxis::Offset(
                acacia_ui_paint::UIImageLength::Percent(0.0)
            ),
        ]
    );
}

/// The surface a package attaches is replaced content too, so it is fitted by
/// the same declarations an `<img>` uses. Before this it was fitted by nothing
/// at all, which is why an attached video stretched.
pub fn an_attached_surface_is_replaced_content_and_outranks_an_authored_src() {
    let (mut world, entity) = input_canvas(IMG_DOC, 200, 200);
    let photo = node_index(&world, entity, "#photo");
    let attached = acacia_ui_paint::UIDynamicSourceId::new(
        PRIMARY_WINDOW_ID,
        acacia_ui_api::UIElementId::new(4, 1),
    );
    world
        .get_resource_mut::<UIDocumentStore>()
        .unwrap()
        .get_mut(entity)
        .unwrap()
        .live_node_mut(photo)
        .unwrap()
        .set_dynamic_image(Some(attached));

    ui_paint_system(&mut world);

    let painted = painted_images(&world);
    assert_eq!(painted.len(), 1, "the surface stands in: {painted:?}");
    assert_eq!(painted[0].0, acacia_ui_paint::UIImageSource::Dynamic(attached));
    assert_eq!(
        object_layout(painted[0].1).fit,
        acacia_ui_api::UIObjectFit::Contain
    );
}
// -----------------------------------------------------------------------
// Replaced images: the pixels an element presents as its own content, as
// against the backdrop its background longhands paint behind them.
// -----------------------------------------------------------------------

/// Every image the frame painted, in paint order, with the source it draws
/// from and the vocabulary that will size it.
pub(crate) fn painted_images(
    world: &World,
) -> Vec<(
    acacia_ui_paint::UIImageSource,
    acacia_ui_paint::UIImagePlacement,
)> {
    let draw_list = world.resource::<UIDrawList>();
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

pub(crate) fn object_layout(
    placement: acacia_ui_paint::UIImagePlacement,
) -> acacia_ui_paint::UIObjectImageLayout {
    match placement {
        acacia_ui_paint::UIImagePlacement::Object(layout) => layout,
        other => panic!("expected replaced content, found {other:?}"),
    }
}

pub(crate) const IMG_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#photo {
  display: flex;
  width: 100px;
  height: 60px;
  object-fit: contain;
  object-position: left top;
}
</style></head><body><img id="photo" src="photos/hero.png"></body></html>"#;

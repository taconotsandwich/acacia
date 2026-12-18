pub fn escape_closes_the_topmost_popup_that_asked_for_it() {
    let (mut world, canvas) = navigation_world(MODAL_DOC);
    let dialog = raise(
        &mut world,
        canvas,
        "#dialog",
        "#opener",
        UIPopupBehavior::modal(),
    );
    let menu = raise(
        &mut world,
        canvas,
        "#menu",
        "#field",
        UIPopupBehavior::menu(),
    );

    hold_keys(&mut world, &["Escape"]);
    assert_eq!(
        closed(&world),
        vec![(menu, acacia_ui_api::UIPopupReason::Escape)],
        "one press of Escape closes the one popup on top"
    );
    assert!(up(&world, canvas, dialog), "and no more than that");

    hold_keys(&mut world, &[]);
    hold_keys(&mut world, &["Escape"]);
    assert_eq!(
        closed(&world),
        vec![(dialog, acacia_ui_api::UIPopupReason::Escape)],
        "the next press closes what is now on top"
    );
}

/// `#opener` and `#field` are the two focusable boxes a popup opens against.
/// `#dialog` and `#menu` are written parked out of the way, because a closed
/// popup is an ordinary box: where they sit closed must not be where a test
/// presses. Opened against their anchors they land at 0,20 and 0,80.
/// `#context` is the context menu of `#opener`.
pub(crate) const MODAL_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#opener { position: absolute; left: 0; top: 0; width: 60px; height: 20px; }
#field { position: absolute; left: 0; top: 60px; width: 60px; height: 20px; }
#dialog { position: absolute; left: 100px; top: 40px; width: 60px; height: 30px; }
#item { width: 60px; height: 30px; }
#menu { position: absolute; left: 100px; top: 0; width: 60px; height: 20px; }
</style></head><body>
  <div id="opener" acacia-contextmenu="context" tabindex="0"></div>
  <div id="field" tabindex="0"></div>
  <div id="dialog"><div id="item" tabindex="0"></div></div>
  <div id="menu"></div>
  <menu id="context" popover="auto"></menu>
</body></html>"#;

/// Open `selector` against `anchor` behaving as `behavior`, and settle the
/// document so the popup has a box to be pointed at. Nothing is routed: the
/// frame a test drives next is the first one that sees the popup, which is
/// where a person's first press after a menu opened lands too.
pub(crate) fn raise(
    world: &mut World,
    canvas: acacia_core::Entity,
    selector: &str,
    anchor: &str,
    behavior: UIPopupBehavior,
) -> u32 {
    let node = node_index(world, canvas, selector);
    let against = node_index(world, canvas, anchor);
    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(canvas)
        .expect("the canvas is mounted")
        .open_popup(node, UIPopupAnchor::Element(against), BELOW, behavior);
    settle_documents(world);
    ui_popup_placement_system(world);
    node
}

/// Whether `node` is still projected on `canvas`.
pub(crate) fn up(world: &World, canvas: acacia_core::Entity, node: u32) -> bool {
    world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .expect("the canvas is mounted")
        .popups
        .is_open(node)
}

/// Every popup this frame said had closed, and why.
pub(crate) fn closed(world: &World) -> Vec<(u32, acacia_ui_api::UIPopupReason)> {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.what() == (UIEventId::Popup, UIEventPhase::End))
        .map(|record| {
            let acacia_ui_api::UIActionPayloadData::Popup(closed) = record
                .event
                .payload
                .data()
                .expect("a published close should decode")
            else {
                panic!("a close must carry a close payload");
            };
            (record.node, closed.reason)
        })
        .collect()
}

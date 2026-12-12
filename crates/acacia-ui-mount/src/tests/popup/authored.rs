use acacia_ui_api::UiPopupSide;

use crate::inspection::{UiCanvasSnapshotContext, UiInspectionQuery, snapshot_mounted_canvas};
use crate::popup::{UiPopupAnchor, UiPopupTag, authored};
use crate::test_support::systems::navigation_world;
use crate::{UiCollectionId, UiCollectionRecord, UiSelectionKey, replace_presentation_collection};

const AUTHORED_HTML: &str = r##"<html><head><style>
html, body { margin: 0; padding: 0; width: 400px; height: 400px; }
#anchor-doc { anchor-name: --doc; width: 40px; height: 20px; }
#other-anchor { anchor-name: --other; width: 40px; height: 20px; }
#pop-hint { margin-bottom: 6px; position-area: top span-left; position-try-fallbacks: flip-block; }
#pop-auto { margin-bottom: 12px; position-area: bottom span-right; position-try-fallbacks: flip-inline; }
#pop-manual { position-anchor: none; position-try-fallbacks: flip-block flip-inline; }
#pop-empty { position-try-fallbacks: none; }
#pop-doc { position-anchor: --doc; }
#inv-delay { interest-delay-start: 250ms; interest-delay-end: 125ms; }
#hidden-box { display: none; }
#no-ptr { pointer-events: none; }
</style>
<template name="row">
  <div id="row-box" acacia-item-key="$key">
    <div id="row-anchor" style="anchor-name: --row;"></div>
    <div id="row-pop" popover="auto" style="position-anchor: --row;"></div>
    <div id="row-doc-pop" popover="auto" style="position-anchor: --doc;"></div>
  </div>
</template>
</head><body>
<div id="other-anchor"></div>
<div id="anchor-doc"></div>
<div id="pop-hint" popover="hint">Hint</div>
<div id="pop-auto" popover="auto">Auto</div>
<div id="pop-manual" popover="manual">Manual</div>
<div id="pop-empty" popover="">Empty</div>
<div id="pop-doc" popover="auto">Doc</div>
<dialog id="dlg-default" open="true"></dialog>
<dialog id="dlg-any" closedby="any" open="false"></dialog>
<dialog id="dlg-req" closedby="closerequest" open=""></dialog>
<dialog id="dlg-none" closedby="none"></dialog>
<select id="sel"><option value="a">A</option></select>
<button id="inv-delay" interestfor="#pop-hint"></button>
<button id="inv-empty" interestfor=""></button>
<button id="inv-none-target" interestfor="none"></button>
<div id="none"></div>
<button id="cmd-btn" command="show-popover" commandfor="#pop-empty"></button>
<div id="ctx-host" acacia-contextmenu="ctx-menu">
  <span id="ctx-child"></span>
  <span id="ctx-none" acacia-contextmenu="none"><span id="ctx-none-child"></span></span>
</div>
<menu id="ctx-menu" popover="auto"></menu>
<div id="plain"></div>
<div id="rows" acacia-items="rows" acacia-item-template="row"></div>
<div id="shown-cmd" command="show-popover"></div>
<div id="shown-ev" acacia-on="click"></div>
<div id="no-ptr" command="show-popover"></div>
<div id="hidden-box"></div>
</body></html>"##;

#[test]
fn authored_tags_behaviors_closedby_placements_and_delays_match_web_attributes() {
    let (mut world, canvas) = navigation_world(AUTHORED_HTML);
    let mut state = world.resource_mut::<crate::UiDocumentStore>().remove(canvas).unwrap();
    let id = |sel: &str| state.find_authored_node(&sel[1..]).expect(sel);

    let pop_hint = id("#pop-hint");
    let pop_auto = id("#pop-auto");
    let pop_manual = id("#pop-manual");
    let pop_empty = id("#pop-empty");
    let dlg_default = id("#dlg-default");
    let dlg_any = id("#dlg-any");
    let dlg_req = id("#dlg-req");
    let dlg_none = id("#dlg-none");
    let plain = id("#plain");

    assert_eq!(authored::tag(state.view(), pop_hint), Some(UiPopupTag::Tooltip));
    assert_eq!(authored::tag(state.view(), pop_auto), Some(UiPopupTag::Popover));
    assert_eq!(authored::tag(state.view(), pop_manual), Some(UiPopupTag::Popover));
    assert_eq!(authored::tag(state.view(), pop_empty), Some(UiPopupTag::Popover));
    assert_eq!(authored::tag(state.view(), dlg_default), Some(UiPopupTag::Dialog));
    assert_eq!(authored::tag(state.view(), plain), None);

    assert_eq!(
        authored::behavior(state.view(), pop_auto),
        UiPopupBehavior {
            modal: false,
            dismiss_on_click_away: true,
            dismiss_on_escape: true,
        }
    );
    assert_eq!(
        authored::behavior(state.view(), pop_empty),
        UiPopupBehavior {
            modal: false,
            dismiss_on_click_away: true,
            dismiss_on_escape: true,
        }
    );
    assert_eq!(
        authored::behavior(state.view(), pop_manual),
        UiPopupBehavior {
            modal: false,
            dismiss_on_click_away: false,
            dismiss_on_escape: false,
        }
    );
    assert_eq!(
        authored::behavior(state.view(), pop_hint),
        UiPopupBehavior {
            modal: false,
            dismiss_on_click_away: true,
            dismiss_on_escape: true,
        }
    );
    assert_eq!(
        authored::behavior(state.view(), dlg_default),
        UiPopupBehavior {
            modal: false,
            dismiss_on_click_away: false,
            dismiss_on_escape: false,
        }
    );
    assert_eq!(
        authored::modal_behavior(state.view(), dlg_default),
        UiPopupBehavior {
            modal: true,
            dismiss_on_click_away: false,
            dismiss_on_escape: true,
        }
    );
    assert_eq!(
        authored::modal_behavior(state.view(), dlg_any),
        UiPopupBehavior {
            modal: true,
            dismiss_on_click_away: true,
            dismiss_on_escape: true,
        }
    );
    assert_eq!(
        authored::modal_behavior(state.view(), dlg_req),
        UiPopupBehavior {
            modal: true,
            dismiss_on_click_away: false,
            dismiss_on_escape: true,
        }
    );
    assert_eq!(
        authored::modal_behavior(state.view(), dlg_none),
        UiPopupBehavior {
            modal: true,
            dismiss_on_click_away: false,
            dismiss_on_escape: false,
        }
    );

    assert_eq!(
        authored::placement(state.view(), pop_hint),
        UiPopupPlacement {
            side: UiPopupSide::Top,
            alignment: UiPopupAlignment::End,
            offset: UiLengthPercentage {
                value: 6.0,
                unit: UiLengthPercentageUnit::Px,
            },
        }
    );
    assert_eq!(
        authored::placement(state.view(), pop_auto),
        UiPopupPlacement {
            side: UiPopupSide::Bottom,
            alignment: UiPopupAlignment::Start,
            offset: UiLengthPercentage {
                value: 0.0,
                unit: UiLengthPercentageUnit::Px,
            },
        }
    );
    assert!(authored::flips_on_side(state.view(), pop_manual, UiPopupSide::Top));
    assert!(authored::flips_on_side(state.view(), pop_manual, UiPopupSide::Left));
    assert!(!authored::flips_on_side(state.view(), pop_empty, UiPopupSide::Bottom));
    assert!(!authored::flips_on_side(state.view(), pop_empty, UiPopupSide::Right));

    let inv_delay = id("#inv-delay");
    assert!((authored::tooltip_delay(state.view(), inv_delay) - 0.25).abs() < 1e-6);
    assert!((authored::tooltip_end_delay(state.view(), inv_delay) - 0.125).abs() < 1e-6);
    assert!((authored::tooltip_delay(state.view(), plain) - 0.5).abs() < 1e-6);
    assert_eq!(authored::tooltip_end_delay(state.view(), plain), 0.0);

    assert!(authored::is_open(state.view(), dlg_default));
    assert!(!authored::is_open(state.view(), dlg_any));
    assert!(authored::is_open(state.view(), dlg_req));
    assert!(!authored::is_open(state.view(), dlg_none));

    // Invoker targets, context menus, and anchor resolution (CSS + collection scope + invoker fallback).
    assert_eq!(
        authored::invoker_target(&state, inv_delay, authored::INTEREST_FOR),
        Some(pop_hint)
    );
    assert_eq!(authored::invoker_target(&state, id("#inv-empty"), authored::INTEREST_FOR), None);
    assert_eq!(
        authored::invoker_target(&state, id("#inv-none-target"), authored::INTEREST_FOR),
        Some(id("#none"))
    );
    assert_eq!(authored::invoker_target(&state, id("#ctx-none"), "acacia-contextmenu"), None);
    assert_eq!(authored::invoker_target(&state, id("#cmd-btn"), authored::COMMAND_FOR), Some(pop_empty));

    assert!(authored::keeps_secondary_press(state.view(), id("#ctx-none")));
    assert!(!authored::keeps_secondary_press(state.view(), id("#ctx-host")));
    assert_eq!(authored::context_target(&state, id("#ctx-menu")), Some(id("#ctx-host")));
    assert_eq!(authored::context_target(&state, plain), None);
    assert_eq!(authored::context_menu_target(&state, id("#ctx-child")), Some(id("#ctx-menu")));
    assert_eq!(authored::context_menu_target(&state, id("#ctx-none-child")), None);

    assert_eq!(authored::anchor(&state, pop_manual), None);
    assert_eq!(authored::anchor(&state, pop_hint), Some(UiPopupAnchor::Element(inv_delay)));
    assert_eq!(authored::anchor(&state, pop_empty), Some(UiPopupAnchor::Element(id("#cmd-btn"))));
    assert_eq!(
        authored::anchor(&state, id("#pop-doc")),
        Some(UiPopupAnchor::Element(id("#anchor-doc")))
    );
    let anchor_doc = id("#anchor-doc");
    let sel = id("#sel");
    let sel_popup = crate::systems::controls::select::popup(state.view(), sel).unwrap();
    assert_eq!(authored::anchor(&state, sel_popup), Some(UiPopupAnchor::Element(sel)));

    // Collection-scoped anchor-name binds each item's popup to its own item's anchor,
    // while --doc falls back to document scope.
    let rows_id = UiCollectionId::from_name("rows");
    replace_presentation_collection(
        &mut state,
        rows_id,
        vec![
            UiCollectionRecord::new(UiSelectionKey::Integer(1), Vec::new()),
            UiCollectionRecord::new(UiSelectionKey::Integer(2), Vec::new()),
        ],
    )
    .unwrap();
    world.resource_mut::<crate::UiDocumentStore>().insert(canvas, state);
    crate::systems::style::ui_css_restyle_system(&mut world);
    crate::systems::style::ui_style_resolution_system(&mut world);
    let state = world.resource_mut::<crate::UiDocumentStore>().remove(canvas).unwrap();
    let rows_elem = state.element_handle("rows").unwrap();
    let r2_anchor = state
        .resolve(
            state
                .collection_item_handle(rows_elem, &UiSelectionKey::Integer(2), "row-anchor")
                .unwrap(),
        )
        .unwrap();
    let r2_pop = state
        .resolve(
            state
                .collection_item_handle(rows_elem, &UiSelectionKey::Integer(2), "row-pop")
                .unwrap(),
        )
        .unwrap();
    let r2_doc_pop = state
        .resolve(
            state
                .collection_item_handle(rows_elem, &UiSelectionKey::Integer(2), "row-doc-pop")
                .unwrap(),
        )
        .unwrap();
    assert_eq!(authored::anchor(&state, r2_pop), Some(UiPopupAnchor::Element(r2_anchor)));
    assert_eq!(authored::anchor(&state, r2_doc_pop), Some(UiPopupAnchor::Element(anchor_doc)));

    // Inspection collect_element: excludes hidden nodes when requested and computes `interactive`.
    let snap = snapshot_mounted_canvas(
        uuid::Uuid::nil(),
        &state,
        &UiCanvasSnapshotContext::default(),
        &UiInspectionQuery {
            include_hidden: false,
            ..Default::default()
        },
    );
    let by_id = |name: &str| snap.elements.iter().find(|el| el.id_attr.as_deref() == Some(name));
    assert!(by_id("hidden-box").is_none(), "display:none excluded when include_hidden=false");
    assert!(by_id("shown-cmd").unwrap().interactive);
    assert!(by_id("shown-ev").unwrap().interactive);
    assert!(!by_id("plain").unwrap().interactive);
    assert!(!by_id("no-ptr").unwrap().interactive);
    let shown_cmd_node = state.find_authored_node("shown-cmd").unwrap();
    let hidden_box_node = state.find_authored_node("hidden-box").unwrap();
    let snap_body = snap.elements.iter().find(|el| el.tag == "body").unwrap();
    assert!(snap_body.children.contains(&shown_cmd_node));
    assert!(!snap_body.children.contains(&hidden_box_node));

    let full = snapshot_mounted_canvas(
        uuid::Uuid::nil(),
        &state,
        &UiCanvasSnapshotContext::default(),
        &UiInspectionQuery {
            include_hidden: true,
            ..Default::default()
        },
    );
    assert!(full.elements.iter().any(|el| el.id_attr.as_deref() == Some("hidden-box")));
    let full_body = full.elements.iter().find(|el| el.tag == "body").unwrap();
    assert!(full_body.children.contains(&hidden_box_node));
}

#[test]
fn unanchored_dialog_centers_and_modal_backdrop_targets_dialog() {
    use crate::presentation::try_presentation_open_modal;
    use crate::systems::hit_test::{hit_test_canvas_at, on_popup_box};
    use crate::test_support::systems::{canvas, input_canvas, node_index};

    let html = r#"<html><head><style>
        html, body { margin: 0; padding: 0; width: 400px; height: 200px; }
        #anchor { position: absolute; left: 10px; top: 10px; width: 40px; height: 20px; }
        #centered-body { width: 100px; height: 40px; }
        #anchored { width: 80px; height: 30px; position-area: bottom span-right; position-try-fallbacks: none; }
        #no-ptr::backdrop { pointer-events: none; }
        #no-ptr { width: 60px; height: 20px; }
    </style></head><body>
        <div id="anchor"></div>
        <dialog id="centered"><div id="centered-body"></div></dialog>
        <dialog id="anchored"></dialog>
        <dialog id="no-ptr"></dialog>
    </body></html>"#;
    let (mut world, entity) = input_canvas(html, 400, 200);
    let centered = node_index(&world, entity, "#centered");
    let anchored = node_index(&world, entity, "#anchored");
    let no_ptr = node_index(&world, entity, "#no-ptr");
    let anchor_id = canvas(&world, entity).element_handle("anchor").unwrap();
    let centered_id = canvas(&world, entity).element_handle("centered").unwrap();
    let anchored_id = canvas(&world, entity).element_handle("anchored").unwrap();
    let no_ptr_id = canvas(&world, entity).element_handle("no-ptr").unwrap();

    {
        let store = world.resource_mut::<crate::UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        assert!(try_presentation_open_modal(state, None, entity, centered_id, None).unwrap());
    }
    crate::systems::style::ui_style_resolution_system(&mut world);
    crate::systems::layout::ui_layout_system(&mut world);
    crate::systems::popup::ui_popup_placement_system(&mut world);

    let state = canvas(&world, entity);
    let rect = state.layout_rect(centered).unwrap();
    assert_eq!(
        [rect.x, rect.y, rect.width, rect.height],
        [150.0, 80.0, 100.0, 40.0],
        "unanchored modal dialog centers in 400x200 viewport with fit-content size"
    );
    assert_eq!(
        hit_test_canvas_at(&state, [5.0, 5.0]),
        Some(centered),
        "backdrop outside dialog box targets the modal dialog element"
    );
    assert!(!on_popup_box(&state, centered, [5.0, 5.0]));
    assert!(on_popup_box(&state, centered, [200.0, 100.0]));
    drop(state);

    // Anchored dialog with `position-area` keeps anchor positioning.
    {
        let store = world.resource_mut::<crate::UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        state.close_popup(centered);
        assert!(try_presentation_open_modal(state, None, entity, anchored_id, Some(anchor_id)).unwrap());
    }
    crate::systems::style::ui_style_resolution_system(&mut world);
    crate::systems::layout::ui_layout_system(&mut world);
    crate::systems::popup::ui_popup_placement_system(&mut world);
    let state = canvas(&world, entity);
    let anchored_rect = state.layout_rect(anchored).unwrap();
    assert_eq!(
        [anchored_rect.x, anchored_rect.y],
        [10.0, 30.0],
        "anchored dialog keeps anchor placement below #anchor"
    );
    drop(state);

    // `::backdrop { pointer-events: none; }` opts out of backdrop hit testing.
    {
        let store = world.resource_mut::<crate::UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        state.close_popup(anchored);
        assert!(try_presentation_open_modal(state, None, entity, no_ptr_id, None).unwrap());
    }
    crate::systems::style::ui_style_resolution_system(&mut world);
    crate::systems::layout::ui_layout_system(&mut world);
    crate::systems::popup::ui_popup_placement_system(&mut world);
    let state = canvas(&world, entity);
    assert_ne!(hit_test_canvas_at(&state, [5.0, 5.0]), Some(no_ptr));
}

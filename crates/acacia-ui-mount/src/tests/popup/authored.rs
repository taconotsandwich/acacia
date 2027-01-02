use acacia_ui_api::UIPopupSide;

use crate::inspection::{UICanvasSnapshotContext, UIInspectionQuery, snapshot_mounted_canvas};
use crate::popup::{UIPopupAnchor, UIPopupTag, authored};
use crate::test_support::systems::navigation_world;
use crate::{UICollectionId, UICollectionRecord, UISelectionKey, replace_presentation_collection};

const AUTHORED_HTML: &str = r##"<!DOCTYPE html><html><head><style>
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
<dialog id="dlg-any" closedby="any"></dialog>
<dialog id="dlg-req" closedby="closerequest" open=""></dialog>
<dialog id="dlg-none" closedby="none"></dialog>
<select id="sel"><option value="a">A</option></select>
<button id="inv-delay" interestfor="pop-hint"></button>
<button id="inv-empty" interestfor=""></button>
<button id="inv-none-target" interestfor="none"></button>
<div id="none"></div>
<button id="cmd-btn" command="show-popover" commandfor="pop-empty"></button>
<button id="cmd-hash" command="show-popover" commandfor="#pop-empty"></button>
<button id="inv-hash" interestfor="#pop-hint"></button>
<div id="ctx-host" acacia-contextmenu="ctx-menu">
  <span id="ctx-child"></span>
  <span id="ctx-none" acacia-contextmenu="none"><span id="ctx-none-child"></span></span>
</div>
<menu id="ctx-menu" popover="auto"></menu>
<div id="plain"></div>
<div id="rows" acacia-items="rows" acacia-item-template="row"></div>
<div id="shown-cmd" command="show-popover"></div>
<div id="shown-ev"></div>
<div id="no-ptr" command="show-popover"></div>
<div id="hidden-box"></div>
</body></html>"##;

#[test]
fn authored_tags_behaviors_closedby_placements_and_delays_match_web_attributes() {
    let (mut world, canvas) = navigation_world(AUTHORED_HTML);
    let mut state = world.resource_mut::<crate::UIDocumentStore>().remove(canvas).unwrap();
    let anchor_doc = {
        let id = |sel: &str| state.find_authored_node(&world, &sel[1..]).expect(sel);
        let views = UIWorldViews::new(&world);
        let view = views.tree(&state);

        let pop_hint = id("#pop-hint");
        let pop_auto = id("#pop-auto");
        let pop_manual = id("#pop-manual");
        let pop_empty = id("#pop-empty");
        let dlg_default = id("#dlg-default");
        let dlg_any = id("#dlg-any");
        let dlg_req = id("#dlg-req");
        let dlg_none = id("#dlg-none");
        let plain = id("#plain");

        assert_eq!(authored::tag(view, pop_hint), Some(UIPopupTag::Tooltip));
        assert_eq!(authored::tag(view, pop_auto), Some(UIPopupTag::Popover));
        assert_eq!(authored::tag(view, pop_manual), Some(UIPopupTag::Popover));
        assert_eq!(authored::tag(view, pop_empty), Some(UIPopupTag::Popover));
        assert_eq!(authored::tag(view, dlg_default), Some(UIPopupTag::Dialog));
        assert_eq!(authored::tag(view, plain), None);

        assert_eq!(
            authored::behavior(view, pop_auto),
            UIPopupBehavior {
                modal: false,
                dismiss_on_click_away: true,
                dismiss_on_escape: true,
            }
        );
        assert_eq!(
            authored::behavior(view, pop_empty),
            UIPopupBehavior {
                modal: false,
                dismiss_on_click_away: true,
                dismiss_on_escape: true,
            }
        );
        assert_eq!(
            authored::behavior(view, pop_manual),
            UIPopupBehavior {
                modal: false,
                dismiss_on_click_away: false,
                dismiss_on_escape: false,
            }
        );
        assert_eq!(
            authored::behavior(view, pop_hint),
            UIPopupBehavior {
                modal: false,
                dismiss_on_click_away: true,
                dismiss_on_escape: true,
            }
        );
        assert_eq!(
            authored::behavior(view, dlg_default),
            UIPopupBehavior {
                modal: false,
                dismiss_on_click_away: false,
                dismiss_on_escape: false,
            }
        );
        assert_eq!(
            authored::modal_behavior(view, dlg_default),
            UIPopupBehavior {
                modal: true,
                dismiss_on_click_away: false,
                dismiss_on_escape: true,
            }
        );
        assert_eq!(
            authored::closed_by(view, dlg_any, authored::modal_behavior(view, dlg_any)),
            UIPopupBehavior {
                modal: true,
                dismiss_on_click_away: true,
                dismiss_on_escape: true,
            }
        );
        assert_eq!(
            authored::closed_by(view, dlg_req, authored::modal_behavior(view, dlg_req)),
            UIPopupBehavior {
                modal: true,
                dismiss_on_click_away: false,
                dismiss_on_escape: true,
            }
        );
        assert_eq!(
            authored::closed_by(view, dlg_none, authored::modal_behavior(view, dlg_none)),
            UIPopupBehavior {
                modal: true,
                dismiss_on_click_away: false,
                dismiss_on_escape: false,
            }
        );

        let unstated = authored::modal_behavior(view, dlg_default);
        assert_eq!(authored::closed_by(view, dlg_default, unstated), unstated);

        assert_eq!(
            authored::placement(view, pop_hint),
            UIPopupPlacement {
                side: UIPopupSide::Top,
                alignment: UIPopupAlignment::End,
                offset: UILengthPercentage {
                    value: 6.0,
                    unit: UILengthPercentageUnit::Px,
                },
            }
        );
        assert_eq!(
            authored::placement(view, pop_auto),
            UIPopupPlacement {
                side: UIPopupSide::Bottom,
                alignment: UIPopupAlignment::Start,
                offset: UILengthPercentage {
                    value: 0.0,
                    unit: UILengthPercentageUnit::Px,
                },
            }
        );
        assert!(authored::flips_on_side(view, pop_manual, UIPopupSide::Top));
        assert!(authored::flips_on_side(view, pop_manual, UIPopupSide::Left));
        assert!(!authored::flips_on_side(view, pop_empty, UIPopupSide::Bottom));
        assert!(!authored::flips_on_side(view, pop_empty, UIPopupSide::Right));

        let inv_delay = id("#inv-delay");
        assert!((authored::tooltip_delay(view, inv_delay) - 0.25).abs() < 1e-6);
        assert!((authored::tooltip_end_delay(view, inv_delay) - 0.125).abs() < 1e-6);
        assert!((authored::tooltip_delay(view, plain) - 0.5).abs() < 1e-6);
        assert_eq!(authored::tooltip_end_delay(view, plain), 0.0);

        assert!(authored::is_open(view, dlg_default));
        assert!(!authored::is_open(view, dlg_any));
        assert!(authored::is_open(view, dlg_req));
        assert!(!authored::is_open(view, dlg_none));

        // Invoker targets, context menus, and anchor resolution (CSS + collection scope + invoker fallback).
        assert_eq!(
            authored::invoker_target(&world, &state, inv_delay, authored::INTEREST_FOR),
            Some(pop_hint)
        );
        assert_eq!(
            authored::invoker_target(&world, &state, id("#inv-empty"), authored::INTEREST_FOR),
            None
        );
        assert_eq!(
            authored::invoker_target(&world, &state, id("#inv-none-target"), authored::INTEREST_FOR),
            Some(id("#none"))
        );
        assert_eq!(
            authored::invoker_target(&world, &state, id("#ctx-none"), "acacia-contextmenu"),
            None
        );
        assert_eq!(
            authored::invoker_target(&world, &state, id("#cmd-btn"), authored::COMMAND_FOR),
            Some(pop_empty)
        );
        // An IDREF is the id as written: a leading `#` is part of the name.
        assert_eq!(
            authored::invoker_target(&world, &state, id("#cmd-hash"), authored::COMMAND_FOR),
            None
        );
        assert_eq!(
            authored::invoker_target(&world, &state, id("#inv-hash"), authored::INTEREST_FOR),
            None
        );

        assert!(authored::keeps_secondary_press(view, id("#ctx-none")));
        assert!(!authored::keeps_secondary_press(view, id("#ctx-host")));
        assert_eq!(
            authored::context_target(&world, &state, id("#ctx-menu")),
            Some(id("#ctx-host"))
        );
        assert_eq!(authored::context_target(&world, &state, plain), None);
        assert_eq!(
            authored::context_menu_target(&world, &state, id("#ctx-child")),
            Some(id("#ctx-menu"))
        );
        assert_eq!(
            authored::context_menu_target(&world, &state, id("#ctx-none-child")),
            None
        );

        assert_eq!(authored::anchor(&world, &state, pop_manual), None);
        assert_eq!(
            authored::anchor(&world, &state, pop_hint),
            Some(UIPopupAnchor::Element(inv_delay))
        );
        assert_eq!(
            authored::anchor(&world, &state, pop_empty),
            Some(UIPopupAnchor::Element(id("#cmd-btn")))
        );
        let anchor_doc = id("#anchor-doc");
        assert_eq!(
            authored::anchor(&world, &state, id("#pop-doc")),
            Some(UIPopupAnchor::Element(anchor_doc))
        );
        let sel = id("#sel");
        let sel_popup = crate::systems::controls::select::popup(view, sel).unwrap();
        assert_eq!(
            authored::anchor(&world, &state, sel_popup),
            Some(UIPopupAnchor::Element(sel))
        );
        anchor_doc
    };

    // Collection-scoped anchor-name binds each item's popup to its own item's anchor,
    // while --doc falls back to document scope.
    let rows_id = UICollectionId::from_name("rows");
    replace_presentation_collection(
        &mut world,
        &mut state,
        rows_id,
        vec![
            UICollectionRecord::new(UISelectionKey::Integer(1), Vec::new()),
            UICollectionRecord::new(UISelectionKey::Integer(2), Vec::new()),
        ],
    )
    .unwrap();
    world.resource_mut::<crate::UIDocumentStore>().insert(canvas, state);
    crate::systems::style::ui_css_restyle_system(&mut world);
    crate::systems::style::ui_style_resolution_system(&mut world);
    let mut state = world.resource_mut::<crate::UIDocumentStore>().remove(canvas).unwrap();
    let rows_elem = state.element_handle(&world, "rows").unwrap();
    let r2_anchor = state
        .resolve(
            &world,
            state
                .collection_item_handle(&world, rows_elem, &UISelectionKey::Integer(2), "row-anchor")
                .unwrap(),
        )
        .unwrap();
    let r2_pop = state
        .resolve(
            &world,
            state
                .collection_item_handle(&world, rows_elem, &UISelectionKey::Integer(2), "row-pop")
                .unwrap(),
        )
        .unwrap();
    let r2_doc_pop = state
        .resolve(
            &world,
            state
                .collection_item_handle(&world, rows_elem, &UISelectionKey::Integer(2), "row-doc-pop")
                .unwrap(),
        )
        .unwrap();
    assert_eq!(
        authored::anchor(&world, &state, r2_pop),
        Some(UIPopupAnchor::Element(r2_anchor))
    );
    assert_eq!(
        authored::anchor(&world, &state, r2_doc_pop),
        Some(UIPopupAnchor::Element(anchor_doc))
    );

    struct NoopListener;
    impl acacia_ui_api::UIListenerCallback for NoopListener {
        fn call(
            &self,
            _world: &mut acacia_ecs::World,
            _call: acacia_ui_api::UIListenerCall<'_>,
            _outcome: &mut acacia_ui_api::UIDispatchOutcome,
        ) {
        }
        fn owner(&self) -> acacia_ui_api::UIListenerHostKind {
            acacia_ui_api::UIListenerHostKind::Engine
        }
    }
    let shown_ev = state.find_authored_node(&world, "shown-ev").unwrap();
    state
        .add_event_listener(
            &mut world,
            shown_ev,
            "click",
            acacia_ui_api::UIListenerOptions::default()
                .with_capture(false)
                .with_passive(false)
                .with_once(false),
            std::sync::Arc::new(NoopListener),
        )
        .unwrap();

    // Inspection collect_element: excludes hidden nodes when requested and computes `interactive`.
    let snap = snapshot_mounted_canvas(
        &world,
        uuid::Uuid::nil(),
        &state,
        &UICanvasSnapshotContext::default(),
        &UIInspectionQuery {
            include_hidden: false,
            ..Default::default()
        },
    );
    let by_id = |name: &str| snap.elements.iter().find(|el| el.id_attr.as_deref() == Some(name));
    assert!(
        by_id("hidden-box").is_none(),
        "display:none excluded when include_hidden=false"
    );
    assert!(by_id("shown-cmd").unwrap().interactive);
    assert!(by_id("shown-ev").unwrap().interactive);
    assert!(!by_id("plain").unwrap().interactive);
    assert!(!by_id("no-ptr").unwrap().interactive);
    let shown_cmd_node = state.find_authored_node(&world, "shown-cmd").unwrap();
    let hidden_box_node = state.find_authored_node(&world, "hidden-box").unwrap();
    let snap_body = snap.elements.iter().find(|el| el.tag == "body").unwrap();
    assert!(snap_body.children.contains(&shown_cmd_node.index()));
    assert!(!snap_body.children.contains(&hidden_box_node.index()));

    let full = snapshot_mounted_canvas(
        &world,
        uuid::Uuid::nil(),
        &state,
        &UICanvasSnapshotContext::default(),
        &UIInspectionQuery {
            include_hidden: true,
            ..Default::default()
        },
    );
    assert!(
        full.elements
            .iter()
            .any(|el| el.id_attr.as_deref() == Some("hidden-box"))
    );
    let full_body = full.elements.iter().find(|el| el.tag == "body").unwrap();
    assert!(full_body.children.contains(&hidden_box_node.index()));
}

#[test]
fn unanchored_dialog_centers_and_modal_backdrop_targets_dialog() {
    use crate::presentation::try_presentation_open_modal;
    use crate::systems::hit_test::{hit_test_canvas_at, on_popup_box};
    use crate::test_support::systems::{canvas, input_canvas, node_index, with_canvas_mut};

    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 400px; height: 200px; }
        #anchor { position: absolute; left: 10px; top: 10px; width: 40px; height: 20px; }
        #centered { padding: 0; border: 0; }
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
    let anchor_id = canvas(&world, entity).element_handle(&world, "anchor").unwrap();
    let centered_id = canvas(&world, entity).element_handle(&world, "centered").unwrap();
    let anchored_id = canvas(&world, entity).element_handle(&world, "anchored").unwrap();
    let no_ptr_id = canvas(&world, entity).element_handle(&world, "no-ptr").unwrap();

    with_canvas_mut(&mut world, entity, |world, state| {
        assert!(try_presentation_open_modal(world, state, None, entity, centered_id, None).unwrap());
    });
    crate::systems::style::ui_style_resolution_system(&mut world);
    crate::systems::layout::ui_layout_system(&mut world);
    crate::systems::popup::ui_popup_placement_system(&mut world);

    let state = canvas(&world, entity);
    let rect = state.layout_rect(&world, centered).unwrap();
    assert_eq!(
        [rect.x(), rect.y(), rect.width(), rect.height()],
        [150.0, 80.0, 100.0, 40.0],
        "unanchored modal dialog centers in 400x200 viewport with fit-content size"
    );
    assert_eq!(
        hit_test_canvas_at(&world, &state, [5.0, 5.0]),
        Some(centered),
        "backdrop outside dialog box targets the modal dialog element"
    );
    assert!(!on_popup_box(&world, &state, centered, [5.0, 5.0]));
    assert!(on_popup_box(&world, &state, centered, [200.0, 100.0]));
    drop(state);

    // Anchored dialog with `position-area` keeps anchor positioning.
    with_canvas_mut(&mut world, entity, |world, state| {
        state.close_popup(world, centered);
        assert!(try_presentation_open_modal(world, state, None, entity, anchored_id, Some(anchor_id)).unwrap());
    });
    crate::systems::style::ui_style_resolution_system(&mut world);
    crate::systems::layout::ui_layout_system(&mut world);
    crate::systems::popup::ui_popup_placement_system(&mut world);
    let state = canvas(&world, entity);
    let anchored_rect = state.layout_rect(&world, anchored).unwrap();
    assert_eq!(
        [anchored_rect.x(), anchored_rect.y()],
        [10.0, 30.0],
        "anchored dialog keeps anchor placement below #anchor"
    );
    drop(state);

    // `::backdrop { pointer-events: none; }` opts out of backdrop hit testing.
    with_canvas_mut(&mut world, entity, |world, state| {
        state.close_popup(world, anchored);
        assert!(try_presentation_open_modal(world, state, None, entity, no_ptr_id, None).unwrap());
    });
    crate::systems::style::ui_style_resolution_system(&mut world);
    crate::systems::layout::ui_layout_system(&mut world);
    crate::systems::popup::ui_popup_placement_system(&mut world);
    let state = canvas(&world, entity);
    assert_ne!(hit_test_canvas_at(&world, &state, [5.0, 5.0]), Some(no_ptr));
}

#[test]
fn unanchored_dialog_layout_matches_html_rendering_rules() {
    use crate::presentation::try_presentation_open_modal;
    use crate::test_support::systems::{canvas, input_canvas, node_index, with_canvas_mut};

    let html = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 400px; height: 200px; }
        #before { width: 400px; height: 50px; }
        #body-small { width: 100px; height: 40px; }
        #body-large { width: 600px; height: 400px; }
        #body-bare { width: 600px; height: 400px; }
        #bare-modal { padding: 0; border: 0; }
    </style></head><body>
        <div id="before"></div>
        <dialog id="non-modal" open><div id="body-small"></div></dialog>
        <dialog id="large-modal"><div id="body-large"></div></dialog>
        <dialog id="bare-modal"><div id="body-bare"></div></dialog>
    </body></html>"#;
    let (mut world, entity) = input_canvas(html, 400, 200);
    let non_modal = node_index(&world, entity, "#non-modal");
    let large_modal = node_index(&world, entity, "#large-modal");
    let bare_modal = node_index(&world, entity, "#bare-modal");
    let non_modal_id = canvas(&world, entity).element_handle(&world, "non-modal").unwrap();
    let large_modal_id = canvas(&world, entity).element_handle(&world, "large-modal").unwrap();
    let bare_modal_id = canvas(&world, entity).element_handle(&world, "bare-modal").unwrap();

    // Non-modal unanchored dialog: centered inline, kept at static block position (y=50),
    // with default 3px solid border and 1em (16px) padding -> 138x78 at (131, 50).
    crate::systems::popup::ui_popup_state_system(&mut world);
    crate::systems::style::ui_style_resolution_system(&mut world);
    crate::systems::layout::ui_layout_system(&mut world);
    crate::systems::popup::ui_popup_placement_system(&mut world);
    let state = canvas(&world, entity);
    let rect = state.layout_rect(&world, non_modal).unwrap();
    assert_eq!(
        [rect.x(), rect.y(), rect.width(), rect.height()],
        [131.0, 50.0, 138.0, 78.0],
        "non-modal unanchored dialog centers inline at static block position with UA border and padding"
    );
    drop(state);

    // Reopen the same dialog as modal: centered in both axes -> 138x78 at (131, 61).
    with_canvas_mut(&mut world, entity, |world, state| {
        state.close_popup(world, non_modal);
        assert!(try_presentation_open_modal(world, state, None, entity, non_modal_id, None).unwrap());
    });
    crate::systems::style::ui_style_resolution_system(&mut world);
    crate::systems::layout::ui_layout_system(&mut world);
    crate::systems::popup::ui_popup_placement_system(&mut world);
    let state = canvas(&world, entity);
    let modal_rect = state.layout_rect(&world, non_modal).unwrap();
    assert_eq!(
        [modal_rect.x(), modal_rect.y(), modal_rect.width(), modal_rect.height()],
        [131.0, 61.0, 138.0, 78.0],
        "modal dialog centers in both axes with UA border and padding"
    );
    drop(state);

    // Modal size limits: max-width/max-height calc(100% - 6px - 2em) clamps an oversized
    // default dialog's content box to 362x162 so its border box fits the 400x200 viewport.
    with_canvas_mut(&mut world, entity, |world, state| {
        state.close_popup(world, non_modal);
        assert!(try_presentation_open_modal(world, state, None, entity, large_modal_id, None).unwrap());
    });
    crate::systems::style::ui_style_resolution_system(&mut world);
    crate::systems::layout::ui_layout_system(&mut world);
    crate::systems::popup::ui_popup_placement_system(&mut world);
    let state = canvas(&world, entity);
    let large_rect = state.layout_rect(&world, large_modal).unwrap();
    assert_eq!(
        [large_rect.x(), large_rect.y(), large_rect.width(), large_rect.height()],
        [0.0, 0.0, 400.0, 200.0],
        "oversized modal dialog with UA border and padding clamps to the viewport"
    );
    drop(state);

    // With border and padding removed, the UA max-width/max-height cap limits the box to 362x162.
    with_canvas_mut(&mut world, entity, |world, state| {
        state.close_popup(world, large_modal);
        assert!(try_presentation_open_modal(world, state, None, entity, bare_modal_id, None).unwrap());
    });
    crate::systems::style::ui_style_resolution_system(&mut world);
    crate::systems::layout::ui_layout_system(&mut world);
    crate::systems::popup::ui_popup_placement_system(&mut world);
    let state = canvas(&world, entity);
    let bare_rect = state.layout_rect(&world, bare_modal).unwrap();
    assert_eq!(
        [bare_rect.x(), bare_rect.y(), bare_rect.width(), bare_rect.height()],
        [19.0, 19.0, 362.0, 162.0],
        "oversized modal dialog without border or padding is capped at calc(100% - 6px - 2em)"
    );
}

/// HTML §6.12.2: showing an auto popover hides every other open auto popover
/// that is not one of its ancestors. A popover opened from inside another, or
/// written inside it, keeps it open; a manual popover stays whatever opens.
#[test]
fn showing_an_auto_popover_hides_the_other_auto_popovers_but_not_its_ancestors() {
    let html = r#"<!DOCTYPE html>
<html><head><style>html, body { margin: 0; width: 400px; height: 400px; }</style></head><body>
<div id="first" popover="auto"><button id="opener">Open</button><div id="inner" popover="">Inner</div></div>
<div id="nested" popover="auto">Nested</div>
<div id="second" popover="auto">Second</div>
<div id="manual" popover="manual">Manual</div>
</body></html>"#;
    let (mut world, canvas) = navigation_world(html);
    let node = |world: &acacia_ecs::World, selector: &str| {
        let store = world.resource::<crate::UIDocumentStore>();
        store
            .get(canvas)
            .unwrap()
            .find_authored_node(world, &selector[1..])
            .expect(selector)
    };
    let selectors = ["#first", "#opener", "#inner", "#nested", "#second", "#manual"];
    let [first, opener, inner, nested, second, manual] = selectors.map(|selector| node(&world, selector));
    let open = |world: &mut acacia_ecs::World, popup: Entity, anchor: Option<Entity>| {
        crate::test_support::systems::with_canvas_mut(world, canvas, |world, state| {
            assert!(crate::try_presentation_open_popup(world, state, None, canvas, popup, anchor).unwrap());
        });
    };
    let open_now = |world: &acacia_ecs::World| -> Vec<Entity> {
        let store = world.resource::<crate::UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        [first, inner, nested, second, manual]
            .into_iter()
            .filter(|&popup| state.popups.is_open(popup))
            .collect()
    };

    open(&mut world, manual, None);
    open(&mut world, first, None);
    open(&mut world, nested, Some(opener));
    assert_eq!(open_now(&world), [first, nested, manual]);
    // `nested` hangs off `first` but is no ancestor of `inner`, so it goes.
    open(&mut world, inner, None);
    assert_eq!(open_now(&world), [first, inner, manual]);

    open(&mut world, second, None);
    assert_eq!(open_now(&world), [second, manual]);
}

#[test]
fn a_dialog_the_document_wrote_open_stays_closed_once_it_is_closed() {
    use crate::test_support::systems::{settle_documents, with_canvas_mut};

    let (mut world, canvas) = navigation_world(
        r#"<!DOCTYPE html>
<html><body><dialog id="written" open></dialog></body></html>"#,
    );
    let written = world
        .resource::<crate::UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .find_authored_node(&world, "written")
        .unwrap();
    crate::systems::popup::ui_popup_state_system(&mut world);
    let up = |world: &acacia_ecs::World| {
        world
            .resource::<crate::UIDocumentStore>()
            .get(canvas)
            .unwrap()
            .popups
            .is_open(written)
    };
    assert!(up(&world), "the document says it is open");
    assert!(with_canvas_mut(&mut world, canvas, |world, state| {
        state.close_popup(world, written)
    }));
    for _ in 0..2 {
        settle_documents(&mut world);
        crate::systems::popup::ui_popup_state_system(&mut world);
    }
    assert!(!up(&world), "closing is not undone by what the document wrote");
}

#[test]
fn popup_duplicate_anchor_name_picks_last_in_tree_order() {
    let (mut world, canvas) = navigation_world(
        r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; padding: 0; width: 400px; height: 400px; }
        .dup { anchor-name: --shared; width: 40px; height: 20px; }
        #outer-anc { anchor-name: --nested; width: 40px; height: 20px; }
        #inner-child { anchor-name: --nested; width: 40px; height: 20px; }
        #pop-dup { position-anchor: --shared; }
        #pop-nested { position-anchor: --nested; }
        </style></head><body>
        <div id="first" class="dup"></div>
        <div id="second" class="dup"></div>
        <div id="pop-dup" popover="auto"></div>
        <div id="outer-anc">
          <div id="inner-child"></div>
          <div id="pop-nested" popover="auto"></div>
        </div>
        </body></html>"#,
    );
    let state = world.resource_mut::<crate::UIDocumentStore>().remove(canvas).unwrap();
    let id = |name: &str| state.find_authored_node(&world, name).expect(name);

    assert_eq!(
        authored::anchor(&world, &state, id("pop-dup")),
        Some(UIPopupAnchor::Element(id("second")))
    );
    assert_eq!(
        authored::anchor(&world, &state, id("pop-nested")),
        Some(UIPopupAnchor::Element(id("inner-child")))
    );
}

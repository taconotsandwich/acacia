use super::*;
use acacia_ui_style::Display;
use {acacia_ui_mount::UIBindingValue, acacia_ui_mount::set_presentation_binding};

pub fn tabs_seed_one_selection_and_arrows_wrap_while_tab_visits_only_the_chosen_header() {
    let (mut world, entity) = navigation_world(PAGE);
    let tabs = node_index(&world, entity, "#tabs");
    let a = node_index(&world, entity, "#a");
    let b = node_index(&world, entity, "#b");
    assert_eq!(canvas(&world, entity).selection_at(&world, tabs).index, Some(2));
    {
        let views = UIWorldViews::new(&world);
        assert!(views.tree(&canvas(&world, entity)).is_selected(b));
    }
    assert_eq!(
        canvas(&world, entity)
            .style(&world, node_index(&world, entity, "#pa"))
            .display,
        Display::None
    );
    tab_key(&mut world);
    assert_eq!(focused(&world, entity), Some(b));
    hold_keys(&mut world, &["ArrowRight"]);
    assert_eq!(focused(&world, entity), Some(a));
    assert_eq!(addressed_change(&world, UIPropertyId::VALUE), vec![(entity, tabs)]);
    hold_keys(&mut world, &[]);
    settle_documents(&mut world);
    assert_eq!(
        canvas(&world, entity)
            .style(&world, node_index(&world, entity, "#pb"))
            .display,
        Display::None
    );
    tab_key(&mut world);
    assert_eq!(focused(&world, entity), Some(node_index(&world, entity, "#inside-a")));
}

pub fn details_summary_activation_and_boolean_binding_share_open_and_focus() {
    let (mut world, entity) = navigation_world(PAGE);
    let fold = node_index(&world, entity, "#fold");
    let header = node_index(&world, entity, "#heading");
    let content = node_index(&world, entity, "#content");
    click(&mut world, entity, "#heading");
    {
        let views = UIWorldViews::new(&world);
        assert!(!controls::panels::expanded(views.tree(&canvas(&world, entity)), fold));
    }
    settle_documents(&mut world);
    assert_eq!(canvas(&world, entity).style(&world, content).display, Display::None);
    assert_eq!(focused(&world, entity), Some(header));
    hold_keys(&mut world, &["Space"]);
    {
        let views = UIWorldViews::new(&world);
        assert!(controls::panels::expanded(views.tree(&canvas(&world, entity)), fold));
    }
    assert_eq!(addressed_change(&world, UIPropertyId::VALUE), vec![(entity, fold)]);
    hold_keys(&mut world, &[]);
    settle_documents(&mut world);
    tab_key(&mut world);
    assert_eq!(focused(&world, entity), Some(node_index(&world, entity, "#inside")));
    with_canvas_mut(&mut world, entity, |world, state| {
        set_presentation_binding(
            world,
            state,
            acacia_ui_api::UIBindingId::from_name("expanded"),
            UIBindingValue::boolean(false),
        )
        .unwrap();
        assert_eq!(state.focused_node, Some(header));
        assert_eq!(
            world
                .get::<acacia_ui_mount::components::UIElement>(fold)
                .unwrap()
                .authored_attribute("open"),
            Some("")
        );
    });
    settle_documents(&mut world);
    let tree = semantics(&mut world, entity);
    let semantic = tree.iter().find(|node| node.node == header).unwrap();
    assert_eq!(semantic.role, acacia_ui_mount::UISemanticRole::Disclosure);
    assert_eq!(semantic.state.expanded, Some(false));
    assert!(tree.iter().all(|node| node.node != content));
}

pub fn tabs_use_only_the_authored_orientation_and_report_accessibility_selection() {
    let (mut world, entity) =
        navigation_world(&PAGE.replace("id=\"tabs\"", "id=\"tabs\" aria-orientation=\"vertical\""));
    let a = node_index(&world, entity, "#a");
    let b = node_index(&world, entity, "#b");
    tab_key(&mut world);
    tap_key(&mut world, &[], "ArrowRight");
    assert_eq!(focused(&world, entity), Some(b));
    tap_key(&mut world, &[], "ArrowDown");
    assert_eq!(focused(&world, entity), Some(a));
    settle_documents(&mut world);
    let tree = semantics(&mut world, entity);
    let semantic = tree.iter().find(|node| node.node == a).unwrap();
    assert_eq!(semantic.role, acacia_ui_mount::UISemanticRole::Tab);
    assert!(semantic.state.selected);
}

pub(crate) const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
html, body { width:100%; height:100%; margin:0; padding:0; }
acacia-tabs { display:flex; flex-wrap:wrap; width:180px; }
acacia-tab { width:60px; height:20px; }
acacia-tab-panel { width:180px; height:25px; }
details, summary { width:180px; }
summary, button { height:20px; }
</style></head><body>
<acacia-tabs id="tabs" value="b" acacia-bind-selected-key="chosen"><acacia-tab id="a" value="a">A</acacia-tab><acacia-tab id="disabled" value="disabled" disabled>D</acacia-tab><acacia-tab id="b" value="b">B</acacia-tab><acacia-tab-panel id="pa" value="a"><button id="inside-a">A content</button></acacia-tab-panel><acacia-tab-panel id="pb" value="b"><button id="inside-b">B content</button></acacia-tab-panel></acacia-tabs>
<details id="fold" open acacia-bind-open="expanded"><summary id="heading">Details</summary><div id="content"><button id="inside">Details content</button></div></details>
</body></html>"#;

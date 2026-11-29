use super::*;
use acacia_ui_style::Display;
use {acacia_ui_mount::UiBindingValue, acacia_ui_mount::set_presentation_binding};

pub fn tabs_seed_one_selection_and_arrows_wrap_while_tab_visits_only_the_chosen_header() {
    let (mut world, entity) = navigation_world(PAGE);
    let tabs = node_index(&world, entity, "#tabs");
    let a = node_index(&world, entity, "#a");
    let b = node_index(&world, entity, "#b");
    assert_eq!(canvas(&world, entity).selection_at(tabs).index, Some(2));
    assert!(canvas(&world, entity).view().is_selected(b));
    assert_eq!(
        canvas(&world, entity)
            .style(node_index(&world, entity, "#pa"))
            .display,
        Display::None
    );
    tab_key(&mut world);
    assert_eq!(focused(&world, entity), Some(b));
    hold_keys(&mut world, &["ArrowRight"]);
    assert_eq!(focused(&world, entity), Some(a));
    assert_eq!(
        addressed_change(&world, UiPropertyId::VALUE),
        vec![(entity, tabs)]
    );
    hold_keys(&mut world, &[]);
    settle_documents(&mut world);
    assert_eq!(
        canvas(&world, entity)
            .style(node_index(&world, entity, "#pb"))
            .display,
        Display::None
    );
    tab_key(&mut world);
    assert_eq!(
        focused(&world, entity),
        Some(node_index(&world, entity, "#inside-a"))
    );
}

pub fn foldout_header_activation_and_boolean_binding_share_expanded_and_focus() {
    let (mut world, entity) = navigation_world(PAGE);
    let fold = node_index(&world, entity, "#fold");
    let header = node_index(&world, entity, "#heading");
    let content = node_index(&world, entity, "#content");
    click(&mut world, entity, "#heading");
    assert!(!controls::panels::expanded(
        canvas(&world, entity).view(),
        fold
    ));
    settle_documents(&mut world);
    assert_eq!(canvas(&world, entity).style(content).display, Display::None);
    // The press left focus where it was, as Slint's does; Tab brings it to
    // the header past the chosen tab and its content.
    for _ in 0..3 {
        tab_key(&mut world);
    }
    assert_eq!(focused(&world, entity), Some(header));
    hold_keys(&mut world, &["Space"]);
    assert!(controls::panels::expanded(
        canvas(&world, entity).view(),
        fold
    ));
    assert_eq!(
        addressed_change(&world, UiPropertyId::VALUE),
        vec![(entity, fold)]
    );
    hold_keys(&mut world, &[]);
    settle_documents(&mut world);
    tab_key(&mut world);
    assert_eq!(
        focused(&world, entity),
        Some(node_index(&world, entity, "#inside"))
    );
    let state = world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .unwrap();
    set_presentation_binding(
        state,
        acacia_ui_api::UiBindingId::from_name("expanded"),
        UiBindingValue::Boolean(false),
    )
    .unwrap();
    assert_eq!(state.focused_node, Some(header));
    assert_eq!(state.dom().node(fold).attribute("expanded"), Some(""));
    settle_documents(&mut world);
    let tree = semantics(&mut world, entity);
    let semantic = tree.iter().find(|node| node.node == header).unwrap();
    assert_eq!(semantic.role, acacia_ui_mount::UiSemanticRole::Disclosure);
    assert_eq!(semantic.state.expanded, Some(false));
    assert!(tree.iter().all(|node| node.node != content));
}

pub fn tabs_use_only_the_authored_orientation_and_report_accessibility_selection() {
    let (mut world, entity) =
        navigation_world(&PAGE.replace("id=\"tabs\"", "id=\"tabs\" orientation=\"vertical\""));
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
    assert_eq!(semantic.role, acacia_ui_mount::UiSemanticRole::Tab);
    assert!(semantic.state.selected);
}

pub(crate) const PAGE: &str = r#"<html><head><style>
html, body { width:100%; height:100%; margin:0; padding:0; }
tabs { display:flex; flex-wrap:wrap; width:180px; }
tab { width:60px; height:20px; }
panel { width:180px; height:25px; }
foldout, header { width:180px; }
header, button { height:20px; }
</style></head><body>
<tabs id="tabs" value="b" data-bind-selected-key="chosen"><tab id="a" value="a">A</tab><tab id="disabled" value="disabled" disabled>D</tab><tab id="b" value="b">B</tab><panel id="pa" value="a"><button id="inside-a">A content</button></panel><panel id="pb" value="b"><button id="inside-b">B content</button></panel></tabs>
<foldout id="fold" expanded data-bind-expanded="expanded"><header id="heading">Details</header><panel id="content"><button id="inside">Details content</button></panel></foldout>
</body></html>"#;

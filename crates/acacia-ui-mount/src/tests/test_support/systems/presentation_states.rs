// -----------------------------------------------------------------------
// The states a running interface is in, as the mounted tree answers them
// -----------------------------------------------------------------------
//
// A presentation state is a question about the document as it is right now, so
// each of these drives the runtime into the state and reads back the style the
// rules gave it. The invalidation is half the point: a state that changes
// without a restyle is a rule that stopped being true and kept painting.

/// The red every fixture starts in, so a rule that did not apply is visible.
pub fn is_red(style: &acacia_ui_style::ComputedStyle) -> bool {
    style.color.r() > 0.99 && style.color.g() < 0.01
}

/// The green every state rule paints.
pub fn is_green(style: &acacia_ui_style::ComputedStyle) -> bool {
    style.color.g() > 0.5 && style.color.r() < 0.01
}

pub fn a_placeholder_shown_rule_lasts_exactly_as_long_as_the_hint_does() {
    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
#f { color: #ff0000; }
#f:placeholder-shown { color: #00ff00; }
</style></head><body><input id="f" type="text" placeholder="NAME"></input></body></html>"#,
    );
    let field = state.query_selector(&world, "#f").expect("field");
    assert!(
        is_green(&state.style(&world, field)),
        "an empty field shows its hint"
    );

    assert_eq!(state.write_text_slot(&mut world, field, "typed"), Ok(true));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert!(
        is_red(&state.style(&world, field)),
        "a field holding text shows no hint"
    );

    assert_eq!(state.write_text_slot(&mut world, field, ""), Ok(true));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert!(
        is_green(&state.style(&world, field)),
        "emptying the field brings the hint back"
    );
}

pub fn an_indeterminate_control_is_neither_checked_nor_unchecked() {
    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
#t { color: #ff0000; }
#t:indeterminate { color: #00ff00; }
#t:checked { color: #0000ff; }
</style></head><body><input id="t" type="checkbox" checked="mixed"></body></html>"#,
    );
    let toggle = state.query_selector(&world, "#t").expect("toggle");
    assert!(
        is_green(&state.style(&world, toggle)),
        "a control standing for several others is in the third state"
    );
    assert!(
        !state.is_checked(&world, toggle),
        "the third state is not a checked one"
    );

    assert!(state.set_value_slot(&mut world, toggle, "checked", "true"));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert!(
        state.style(&world, toggle).color.b() > 0.99,
        "settling the control restyles it as checked"
    );
}

pub fn a_selected_rule_follows_the_selection_the_parent_holds() {
    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
.row { color: #ff0000; }
.row[aria-selected="true"] { color: #00ff00; }
</style></head><body><div id="list"><div id="a" class="row" value="a"></div>
<div id="b" class="row" value="b"></div></div></body></html>"#,
    );
    let list = state.query_selector(&world, "#list").expect("list");
    let first = state.query_selector(&world, "#a").expect("first row");
    let second = state.query_selector(&world, "#b").expect("second row");
    assert!(is_red(&state.style(&world, first)) && is_red(&state.style(&world, second)));

    // A selection written as a position names the second element child.
    assert!(state.set_selection_slot(
        &mut world,
        list,
        crate::mounted::MountedSelection {
            index: Some(1),
            keys: Vec::new(),
        }
    ));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert!(is_red(&state.style(&world, first)));
    assert!(is_green(&state.style(&world, second)));

    // The same selection written as a key names the child whose value it is.
    assert!(state.set_selection_slot(
        &mut world,
        list,
        crate::mounted::MountedSelection {
            index: None,
            keys: vec![crate::mounted::UISelectionKey::Text("a".to_owned())],
        }
    ));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert!(
        is_green(&state.style(&world, first)) && is_red(&state.style(&world, second)),
        "the selection moved, so both rows restyled"
    );
}

pub fn selection_reflects_onto_option_checked_and_aria_selected_items() {
    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
option { color: #ff0000; }
option:checked { color: #00ff00; }
acacia-tab { color: #ff0000; }
acacia-tab[aria-selected="true"] { color: #00ff00; }
</style></head><body>
<select id="pick"><option id="opt-a" value="a" selected>A</option><option id="opt-b" value="b">B</option></select>
<acacia-tabs id="tabs" value="one">
<acacia-tab id="tab-1" value="one">One</acacia-tab><acacia-tab id="tab-2" value="two">Two</acacia-tab>
<acacia-tab-panel id="panel-1" value="one">P1</acacia-tab-panel>
<acacia-tab-panel id="panel-2" value="two">P2</acacia-tab-panel></acacia-tabs>
</body></html>"#,
    );
    let pick = state.query_selector(&world, "#pick").unwrap();
    let opt_a = state.query_selector(&world, "#opt-a").unwrap();
    let opt_b = state.query_selector(&world, "#opt-b").unwrap();
    assert!(is_green(&state.style(&world, opt_a)) && is_red(&state.style(&world, opt_b)));
    assert!(state.set_selection_slot(
        &mut world,
        pick,
        crate::mounted::MountedSelection {
            index: None,
            keys: vec![crate::mounted::UISelectionKey::Text("b".to_owned())],
        }
    ));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert!(is_red(&state.style(&world, opt_a)) && is_green(&state.style(&world, opt_b)));

    let tabs = state.query_selector(&world, "#tabs").unwrap();
    let tab1 = state.query_selector(&world, "#tab-1").unwrap();
    let tab2 = state.query_selector(&world, "#tab-2").unwrap();
    let panel1 = state.query_selector(&world, "#panel-1").unwrap();
    {
        let views = crate::ecs_dom::UIWorldViews::new(&world);
        let view = views.tree(&state);
        assert_eq!(view.value(tab1, "aria-selected"), Some("true"));
        assert_eq!(view.value(tab2, "aria-selected"), None);
        assert_eq!(view.value(panel1, "aria-selected"), None);
    }
    assert!(is_green(&state.style(&world, tab1)) && is_red(&state.style(&world, tab2)));

    assert!(state.set_value_slot(&mut world, tabs, "value", "two"));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    {
        let views = crate::ecs_dom::UIWorldViews::new(&world);
        let view = views.tree(&state);
        assert_eq!(view.value(tab1, "aria-selected"), None);
        assert_eq!(view.value(tab2, "aria-selected"), Some("true"));
    }
    assert!(is_red(&state.style(&world, tab1)) && is_green(&state.style(&world, tab2)));

    // Keyed collection views (acacia-list-view, acacia-tree-view, table) also reflect aria-selected.
    let col_doc = r#"<!DOCTYPE html><html><head><style>
.item { color: #ff0000; }
.item[aria-selected="true"] { color: #00ff00; }
</style><template name="row"><tr id="row" class="item" acacia-item-key="$key" style="height: 20px">
<td acacia-bind-text="$item.name"></td></tr></template></head><body>
<table id="tbl" aria-multiselectable="false" acacia-items="rows" acacia-item-template="row">
<thead><tr id="hdr"><th acacia-field="name" style="width: 100px">Name</th></tr></thead>
</table></body></html>"#;
    let (mut world, entity) = input_canvas(col_doc, 300, 200);
    let rec = |k: i64, name: &str| {
        crate::UICollectionRecord::new(
            crate::UISelectionKey::Integer(k),
            vec![(
                acacia_ui_api::UICollectionFieldId::from_name("name"),
                crate::UIBindingValue::text(name.to_owned()),
            )],
        )
    };
    with_canvas_mut(&mut world, entity, |world, st| {
        crate::replace_presentation_collection(
            world,
            st,
            acacia_ui_api::UICollectionId::from_name("rows"),
            vec![rec(1, "Alpha"), rec(2, "Beta")],
        )
        .unwrap();
    });
    ui_layout_system(&mut world);
    let (tbl_handle, r1_handle, r2_handle) = with_canvas_mut(&mut world, entity, |world, st| {
        let tbl = st.element_handle(world, "tbl").unwrap();
        let r1 = st
            .collection_item_handle(world, tbl, &crate::UISelectionKey::Integer(1), "row")
            .unwrap();
        let r2 = st
            .collection_item_handle(world, tbl, &crate::UISelectionKey::Integer(2), "row")
            .unwrap();
        let tbl_idx = st.resolve(world, tbl).unwrap();
        assert!(st.set_selection_slot(
            world,
            tbl_idx,
            crate::mounted::MountedSelection {
                index: None,
                keys: vec![crate::UISelectionKey::Integer(2)],
            }
        ));
        (tbl, r1, r2)
    });
    let _ = tbl_handle;
    ui_style_resolution_system(&mut world);
    let store = world.resource::<UIDocumentStore>();
    let st = store.get(entity).unwrap();
    let r1 = st.resolve(&world, r1_handle).unwrap();
    let r2 = st.resolve(&world, r2_handle).unwrap();
    let hdr = st.query_selector(&world, "#hdr").unwrap();
    {
        let views = crate::ecs_dom::UIWorldViews::new(&world);
        let view = views.tree(st);
        assert_eq!(view.value(hdr, "aria-selected"), None);
        assert_eq!(view.value(r1, "aria-selected"), None);
        assert_eq!(view.value(r2, "aria-selected"), Some("true"));
    }
    assert!(is_red(&st.style(&world, r1)) && is_green(&st.style(&world, r2)));
}

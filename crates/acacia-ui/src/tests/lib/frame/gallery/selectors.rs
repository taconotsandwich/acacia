use super::*;
use acacia_ui_api::UIAuthoringEntryKind::{Attribute, Element, PseudoClass, PseudoElement, Selector};
use acacia_ui_mount::UIWorldViews;

pub(super) const SCENARIOS: &[Scenario] = &[
    Scenario {
        assert: basic,
        entries: &[
            (Selector, "type"),
            (Selector, "class"),
            (Selector, "id"),
            (Selector, "universal"),
            (Selector, "attribute"),
            (Selector, "descendant"),
            (Selector, "child"),
            (PseudoClass, "first-child"),
            (PseudoClass, "last-child"),
        ],
    },
    Scenario {
        assert: states,
        entries: &[
            (PseudoClass, "hover"),
            (PseudoClass, "active"),
            (PseudoClass, "focus"),
            (PseudoClass, "focus-visible"),
            (PseudoClass, "focus-within"),
            (PseudoClass, "checked"),
            (PseudoClass, "indeterminate"),
            (PseudoClass, "disabled"),
            (PseudoClass, "enabled"),
            (PseudoClass, "read-only"),
            (PseudoClass, "read-write"),
            (PseudoClass, "in-range"),
            (PseudoClass, "out-of-range"),
            (PseudoClass, "default"),
            (PseudoClass, "open"),
            (PseudoClass, "popover-open"),
            (PseudoClass, "modal"),
            (PseudoClass, "selected"),
            (PseudoClass, "placeholder-shown"),
            (PseudoClass, "state"),
        ],
    },
    Scenario {
        assert: direction_and_language,
        entries: &[(PseudoClass, "dir"), (PseudoClass, "lang")],
    },
    Scenario {
        assert: an_anchor_with_an_href_matches_link_and_any_link,
        entries: &[(PseudoClass, "link"), (PseudoClass, "any-link")],
    },
    Scenario {
        assert: generated,
        entries: &[
            (PseudoElement, "before"),
            (PseudoElement, "after"),
            (PseudoElement, "selection"),
            (PseudoElement, "placeholder"),
            (PseudoElement, "backdrop"),
            (PseudoElement, "marker"),
            (PseudoElement, "details-content"),
        ],
    },
    Scenario {
        assert: a_select_draws_its_parts_and_mirrors_its_selection,
        entries: &[
            (PseudoElement, "picker(select)"),
            (PseudoElement, "picker-icon"),
            (PseudoElement, "checkmark"),
            (Element, "selectedcontent"),
        ],
    },
    Scenario {
        assert: a_title_shows_its_text_in_a_hint_popover,
        entries: &[(Attribute, "title")],
    },
];

fn basic() {
    for (selector, target) in [
        ("button", "#target"),
        (".target", "#target"),
        ("#target", "#target"),
        ("*", "#target"),
        ("[command=--accept]", "#target"),
        ("div button", "#target"),
        ("div > button", "#target"),
        ("button:first-child", "#target"),
        ("button:last-child", "#other"),
    ] {
        let markup = format!(
            concat!(
                r#"<!DOCTYPE html><html><head><style>"#,
                r#"button {{ width: 40px; height: 20px; }} {selector} {{ width: 73px !important; }}"#,
                r#"</style></head><body><div>"#,
                r#"<button id="target" class="target" command="--accept"></button>"#,
                r#"<button id="other"></button></div></body></html>"#
            ),
            selector = selector
        );
        let (world, entity) = input_canvas(&markup, 300, 100);
        let node = node_index(&world, entity, target);
        assert_eq!(
            canvas(&world, entity).layout_rect(&world, node).unwrap().width(),
            73.0,
            "{selector}"
        );
    }
}

/// `:dir()` matches the direction an element's `dir` gives it, found in its
/// text for `dir=auto`, and `:lang()` the language its nearest `lang` states.
fn direction_and_language() {
    let (world, state) = resolved(concat!(
        "<!DOCTYPE html>\
        <html><head><style>p:dir(rtl) { opacity: 0.5; } span:lang(fr) { opacity: 0.25; }</style></head><body>",
        "<p id=\"auto\" dir=\"auto\">\u{05d0}\u{05d1}</p><p id=\"latin\" dir=\"auto\">abc</p>",
        "<div lang=\"fr-CA\"><span id=\"french\">bonjour</span></div><span id=\"english\" lang=\"en\"></span>",
        "</body></html>",
    ));
    let style = |query: &str| state.style(&world, state.query_selector(&world, query).unwrap());
    assert_eq!(style("#auto").opacity, 0.5);
    assert_eq!(style("#auto").direction, acacia_text::Direction::Rtl);
    assert_eq!(style("#latin").opacity, 1.0);
    assert_eq!(style("#french").opacity, 0.25);
    assert_eq!(style("#english").opacity, 1.0);
}

fn states() {
    let markup = concat!(
        r#"<!DOCTYPE html><html><head><style>html, body { margin: 0; } "#,
        r#"button { width: 80px; height: 24px; color: red; } "#,
        r#"button:hover { color: green; } button:active { color: blue; } "#,
        r#"button:state(alert) { opacity: 0.25; }</style></head>"#,
        r#"<body><button id="target"></button></body></html>"#
    );
    let (mut world, entity) = input_canvas(markup, 200, 100);
    let target = node_index(&world, entity, "#target");
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    assert!(is_green(&canvas(&world, entity).style(&world, target)));
    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    assert!(canvas(&world, entity).style(&world, target).color.b() > 0.99);
    UIDocumentStore::with_instance_mut(&mut world, entity, |world, state| {
        state.write_custom_state_slot(world, target, acacia_ui_style::intern_custom_state("alert"), true);
    })
    .unwrap();
    ui_style_resolution_system(&mut world);
    assert_eq!(canvas(&world, entity).style(&world, target).opacity, 0.25);
    focus_from_the_pointer_is_advertised_only_by_a_control_that_takes_typing();
    focus_within_is_answered_by_every_element_the_focus_is_inside();
    native_checked_toggle_restyles_with_checked_rule();
    an_indeterminate_control_is_neither_checked_nor_unchecked();
    a_selected_rule_follows_the_selection_the_parent_holds();
    a_placeholder_shown_rule_lasts_exactly_as_long_as_the_hint_does();
    let (state_world, state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
            button:disabled { opacity: 0.25; }
            button:enabled { z-index: 2; }
            input:read-write { z-index: 3; }
            input:read-only { opacity: 0.4; }
            input:in-range { border-top-width: 2px; }
            input:out-of-range { border-top-width: 5px; }
            input:default { z-index: 6; }
        </style></head><body>
            <button id="off" disabled></button>
            <button id="on"></button>
            <input id="rw" type="text">
            <input id="ro" type="text" readonly>
            <input id="in" type="number" min="0" max="10" value="4">
            <input id="out" type="number" min="0" max="10" value="20">
            <input id="def" type="checkbox" checked>
        </body></html>"#,
    );
    assert_eq!(
        state
            .style(&state_world, state.query_selector(&state_world, "#off").unwrap())
            .opacity,
        0.25
    );
    assert_eq!(
        state
            .style(&state_world, state.query_selector(&state_world, "#on").unwrap())
            .z_index,
        acacia_ui_style::ZIndex::Integer(2)
    );
    assert_eq!(
        state
            .style(&state_world, state.query_selector(&state_world, "#rw").unwrap())
            .z_index,
        acacia_ui_style::ZIndex::Integer(3)
    );
    assert_eq!(
        state
            .style(&state_world, state.query_selector(&state_world, "#ro").unwrap())
            .opacity,
        0.4
    );
    assert_eq!(
        state
            .style(&state_world, state.query_selector(&state_world, "#in").unwrap())
            .border_width
            .top,
        acacia_ui_style::LengthPercentage::Px(2.0)
    );
    assert_eq!(
        state
            .style(&state_world, state.query_selector(&state_world, "#out").unwrap())
            .border_width
            .top,
        acacia_ui_style::LengthPercentage::Px(5.0)
    );
    assert_eq!(
        state
            .style(&state_world, state.query_selector(&state_world, "#def").unwrap())
            .z_index,
        acacia_ui_style::ZIndex::Integer(6)
    );
    let (open_world, open_state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
            details:open { opacity: 0.7; }
        </style></head><body>
            <details id="det" open><summary>One</summary><div>Body</div></details>
        </body></html>"#,
    );
    assert_eq!(
        open_state
            .style(&open_world, open_state.query_selector(&open_world, "#det").unwrap())
            .opacity,
        0.7
    );
    let popover_markup = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; }
        #pop { width: 40px; height: 20px; }
        #pop:popover-open { z-index: 8; }
        #dlg:modal { z-index: 9; }
    </style></head><body>
        <div id="pop" popover="auto">Pop</div>
        <dialog id="dlg">Modal</dialog>
    </body></html>"#;
    let (mut pop_world, pop_entity) = input_canvas(popover_markup, 200, 100);
    let pop = node_index(&pop_world, pop_entity, "#pop");
    let dlg = node_index(&pop_world, pop_entity, "#dlg");
    {
        use acacia_ui_api::{UILengthPercentage, UIPopupAlignment, UIPopupPlacement, UIPopupSide};
        use acacia_ui_mount::{UIPopupAnchor, UIPopupBehavior};
        let placement = UIPopupPlacement {
            side: UIPopupSide::Bottom,
            alignment: UIPopupAlignment::Start,
            offset: UILengthPercentage::ZERO,
        };
        UIDocumentStore::with_instance_mut(&mut pop_world, pop_entity, |world, state| {
            state.open_popup(
                world,
                pop,
                UIPopupAnchor::Point([0.0, 0.0]),
                placement,
                UIPopupBehavior::menu(),
            );
            state.open_popup(
                world,
                dlg,
                UIPopupAnchor::Point([0.0, 0.0]),
                placement,
                UIPopupBehavior::modal(),
            );
        })
        .unwrap();
    }
    ui_style_resolution_system(&mut pop_world);
    let pop_canvas = canvas(&pop_world, pop_entity);
    assert_eq!(
        pop_canvas.style(&pop_world, pop).z_index,
        acacia_ui_style::ZIndex::Integer(8)
    );
    assert_eq!(
        pop_canvas.style(&pop_world, dlg).z_index,
        acacia_ui_style::ZIndex::Integer(9)
    );
}

fn generated() {
    for (name, slot) in [
        ("before", acacia_ui_style::PseudoElement::Before),
        ("after", acacia_ui_style::PseudoElement::After),
    ] {
        let markup = format!(
            concat!(
                r#"<!DOCTYPE html><html><head><style>#box {{ display: flex; width: 100px; height: 32px; }} "#,
                r#"#box::{name} {{ content: "AB"; color: red; }}</style></head>"#,
                r#"<body><div id="box"></div></body></html>"#
            ),
            name = name
        );
        let (mut world, entity) = input_canvas(&markup, 200, 100);
        let node = node_index(&world, entity, "#box");
        let state = canvas(&world, entity);
        let generated = state.generated.get(node, slot).unwrap();
        assert!(state.layout_tree.layout(generated.taffy_node).width() > 0.0);
        assert!(
            generated
                .shaped
                .as_ref()
                .unwrap()
                .lines
                .iter()
                .any(|line| !line.glyphs.is_empty())
        );
        drop(state);
        ui_paint_system(&mut world);
        assert!(!world.resource::<UIDrawList>().text_instances.is_empty());
    }
    a_selection_rule_replaces_the_fill_the_runtime_would_have_drawn();
    a_disclosure_draws_its_marker_and_body_from_their_parts();
    let placeholder_markup = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; display: flex; }
        #f { width: 120px; height: 24px; color: red; }
        #f::placeholder { color: #00ff00; }
        dialog::backdrop { background-color: rgb(0 0 0 / 0.5); }
    </style></head><body>
        <input id="f" type="text" placeholder="HI"></input><dialog></dialog>
    </body></html>"#;
    let (mut world, entity) = input_canvas(placeholder_markup, 200, 100);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);
    let field = node_index(&world, entity, "#f");
    let views = UIWorldViews::new(&world);
    assert_eq!(
        views
            .tree(&canvas(&world, entity))
            .style_component(field)
            .unwrap()
            .placeholder_color,
        Some(acacia_core::Color::GREEN)
    );
}

/// A `summary` draws its marker in the colour `::marker` gives it, pointing
/// down while its `details` is open and at its content once closed, and the
/// open body paints the background `::details-content` gives it.
fn a_disclosure_draws_its_marker_and_body_from_their_parts() {
    let markup = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; }
        #d { width: 120px; }
        #d::details-content { background-color: #00ff00; }
        #h::marker { color: #ff0000; }
    </style></head><body>
        <details id="d" open><summary id="h">Head</summary><div style="height: 20px"></div></details>
    </body></html>"#;
    let near = |color: [f32; 4], want: [f32; 4]| color.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3);
    let (mut world, entity) = input_canvas(markup, 200, 100);
    let details = node_index(&world, entity, "#d");
    let summary = node_index(&world, entity, "#h");
    ui_paint_system(&mut world);
    {
        let state = canvas(&world, entity);
        let marker = &state.geometry_cache.get(summary).unwrap().control_rects;
        assert!(marker.len() > 2);
        assert!(marker.iter().all(|rect| near(rect.color, [1.0, 0.0, 0.0, 1.0])));
        assert!(marker[0].size[0] > marker[marker.len() - 1].size[0], "open points down");
        let body = &state.geometry_cache.get(details).unwrap().control_rects;
        let fill = body
            .iter()
            .find(|rect| near(rect.color, [0.0, 1.0, 0.0, 1.0]))
            .expect("the open body paints its background");
        assert!((fill.size[1] - 20.0).abs() < 0.5);
        assert!((fill.size[0] - 120.0).abs() < 0.5);
    }
    UIDocumentStore::with_instance_mut(&mut world, entity, |world, state| {
        state.clear_value_slot(world, details, "open");
    })
    .unwrap();
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);
    let state = canvas(&world, entity);
    let marker = &state.geometry_cache.get(summary).unwrap().control_rects;
    let middle = marker.len() / 2;
    assert!(
        marker[middle].size[0] > marker[0].size[0],
        "closed points at the content"
    );
    let body = &state.geometry_cache.get(details).unwrap().control_rects;
    assert!(!body.iter().any(|rect| near(rect.color, [0.0, 1.0, 0.0, 1.0])));
}

/// A select styles its picker through `::picker(select)` and draws its arrow
/// in the colour `::picker-icon` gives it; its options resolve `::checkmark`;
/// and the `selectedcontent` in the button it was written with follows the
/// selection.
fn a_select_draws_its_parts_and_mirrors_its_selection() {
    let markup = concat!(
        r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; }
        #s { appearance: base-select; width: 120px; height: 24px; }
        #s::picker(select) { z-index: 9; }
        #s::picker-icon { color: #ff0000; }
        option::checkmark { color: #00ff00; }
    </style></head><body>"#,
        r#"<select id="s"><button id="face"><selectedcontent id="shown"></selectedcontent></button>"#,
        r#"<option id="a">Alpha</option><option id="b" selected>Beta</option></select></body></html>"#,
    );
    let near = |color: [f32; 4], want: [f32; 4]| color.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3);
    let (mut world, entity) = input_canvas(markup, 200, 100);
    let select = node_index(&world, entity, "#s");
    let shown = node_index(&world, entity, "#shown");
    let alpha = node_index(&world, entity, "#a");
    ui_paint_system(&mut world);
    {
        let state = canvas(&world, entity);
        let views = UIWorldViews::new(&world);
        let view = views.tree(&state);
        let picker = controls::select::popup(view, select).unwrap();
        assert_eq!(state.style(&world, picker).z_index, acacia_ui_style::ZIndex::Integer(9));
        let arrow = &state.geometry_cache.get(select).unwrap().control_rects;
        assert!(arrow.iter().any(|rect| near(rect.color, [1.0, 0.0, 0.0, 1.0])));
        let check = view
            .part_style(alpha, acacia_ui_style::PseudoElement::Checkmark)
            .expect("an option resolves its ::checkmark");
        assert!((check.color.g() - 1.0).abs() < 1e-3);
        assert_eq!(state.direct_text_content(&world, shown).as_deref(), Some("Beta"));
    }
    UIDocumentStore::with_instance_mut(&mut world, entity, |world, state| {
        state.set_selection_slot(
            world,
            select,
            acacia_ui_mount::MountedSelection {
                index: None,
                keys: vec![acacia_ui_mount::UISelectionKey::Text("Alpha".to_owned())],
            },
        );
    })
    .unwrap();
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, shown).as_deref(),
        Some("Alpha")
    );
}

/// HTML §4.16.2: `:link` and `:any-link` match an `a` with an `href`; an `a`
/// without one is no link.
fn an_anchor_with_an_href_matches_link_and_any_link() {
    for pseudo in ["link", "any-link"] {
        let markup = format!(
            concat!(
                r#"<!DOCTYPE html><html><head><style>a {{ display: inline-block; width: 40px; height: 20px; }} "#,
                r#"a:{pseudo} {{ width: 73px; }}</style></head><body>"#,
                r#"<a id="link" href="next.html">Next</a><a id="plain">Plain</a></body></html>"#
            ),
            pseudo = pseudo
        );
        let (world, entity) = input_canvas(&markup, 300, 100);
        let [link, plain] = ["#link", "#plain"].map(|id| node_index(&world, entity, id));
        let state = canvas(&world, entity);
        assert_eq!(state.layout_rect(&world, link).unwrap().width(), 73.0, "{pseudo}");
        assert_eq!(state.layout_rect(&world, plain).unwrap().width(), 40.0, "{pseudo}");
    }
}

/// A `title` shows its text in an internal hint popover, and a runtime write
/// to the `title` rewrites the hint.
fn a_title_shows_its_text_in_a_hint_popover() {
    let (mut world, entity) = input_canvas(
        r##"<!DOCTYPE html><html>
<body><button id="save" title="Save the scene">Save</button><button id="plain">Plain</button></body></html>"##,
        400,
        200,
    );
    let save = node_index(&world, entity, "#save");
    let plain = node_index(&world, entity, "#plain");
    UIDocumentStore::with_instance_mut(&mut world, entity, |world, state| {
        let hint = state.tooltip_node(world, save).expect("a title owns a hint");
        assert_eq!(state.tooltip_node(world, plain), None, "no title, no hint");
        assert_eq!(UIWorldViews::new(world).tree(state).text(hint), Some("Save the scene"));
        assert!(state.set_value_slot(world, save, "title", "Store the scene"));
        assert_eq!(UIWorldViews::new(world).tree(state).text(hint), Some("Store the scene"));
    })
    .unwrap();
}

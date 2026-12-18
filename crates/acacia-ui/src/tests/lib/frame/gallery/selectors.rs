use super::*;
use acacia_ui_api::UIAuthoringEntryKind::{Attribute, Element, PseudoClass, PseudoElement, Selector};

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
            (PseudoElement, "-acacia-scrollbar"),
            (PseudoElement, "-acacia-scrollbar-thumb"),
            (PseudoElement, "-acacia-scrollbar-track"),
            (PseudoElement, "-acacia-scrollbar-button"),
            (PseudoElement, "-acacia-scrollbar-corner"),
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
        assert: a_slider_and_a_progress_bar_draw_their_parts,
        entries: &[
            (PseudoElement, "slider-track"),
            (PseudoElement, "slider-fill"),
            (PseudoElement, "slider-thumb"),
        ],
    },
    Scenario {
        assert: a_title_shows_its_text_in_a_hint_styled_as_its_tooltip,
        entries: &[(Attribute, "title"), (PseudoElement, "-acacia-tooltip")],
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
            canvas(&world, entity).layout_rect(node).unwrap().width,
            73.0,
            "{selector}"
        );
    }
}

/// `:dir()` matches the direction an element's `dir` gives it, found in its
/// text for `dir=auto`, and `:lang()` the language its nearest `lang` states.
fn direction_and_language() {
    let state = resolved(concat!(
        "<!DOCTYPE html>\
        <html><head><style>p:dir(rtl) { opacity: 0.5; } span:lang(fr) { opacity: 0.25; }</style></head><body>",
        "<p id=\"auto\" dir=\"auto\">\u{05d0}\u{05d1}</p><p id=\"latin\" dir=\"auto\">abc</p>",
        "<div lang=\"fr-CA\"><span id=\"french\">bonjour</span></div><span id=\"english\" lang=\"en\"></span>",
        "</body></html>",
    ));
    let style = |query: &str| state.style(state.dom().query_selector(query).unwrap());
    assert_eq!(style("#auto").opacity, 0.5);
    assert_eq!(style("#auto").direction, acacia_ui_style::Direction::Rtl);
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
    assert!(is_green(canvas(&world, entity).style(target)));
    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    assert!(canvas(&world, entity).style(target).color.b > 0.99);
    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .live_node_mut(target)
        .unwrap()
        .write_custom_state(acacia_ui_style::intern_custom_state("alert"), true);
    ui_style_resolution_system(&mut world);
    assert_eq!(canvas(&world, entity).style(target).opacity, 0.25);
    focus_from_the_pointer_is_advertised_only_by_a_control_that_takes_typing();
    focus_within_is_answered_by_every_element_the_focus_is_inside();
    native_checked_toggle_restyles_with_checked_rule();
    an_indeterminate_control_is_neither_checked_nor_unchecked();
    a_selected_rule_follows_the_selection_the_parent_holds();
    a_placeholder_shown_rule_lasts_exactly_as_long_as_the_hint_does();
    let state = resolved(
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
    assert_eq!(state.style(state.dom().query_selector("#off").unwrap()).opacity, 0.25);
    assert_eq!(
        state.style(state.dom().query_selector("#on").unwrap()).z_index,
        acacia_ui_style::ZIndex::Integer(2)
    );
    assert_eq!(
        state.style(state.dom().query_selector("#rw").unwrap()).z_index,
        acacia_ui_style::ZIndex::Integer(3)
    );
    assert_eq!(state.style(state.dom().query_selector("#ro").unwrap()).opacity, 0.4);
    assert_eq!(
        state.style(state.dom().query_selector("#in").unwrap()).border_width.top,
        acacia_ui_style::LengthPercentage::Px(2.0)
    );
    assert_eq!(
        state
            .style(state.dom().query_selector("#out").unwrap())
            .border_width
            .top,
        acacia_ui_style::LengthPercentage::Px(5.0)
    );
    assert_eq!(
        state.style(state.dom().query_selector("#def").unwrap()).z_index,
        acacia_ui_style::ZIndex::Integer(6)
    );
    let open_state = resolved(
        r#"<!DOCTYPE html><html><head><style>
            details:open { opacity: 0.7; }
        </style></head><body>
            <details id="det" open><summary>One</summary><div>Body</div></details>
        </body></html>"#,
    );
    assert_eq!(
        open_state
            .style(open_state.dom().query_selector("#det").unwrap())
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
        let store = pop_world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(pop_entity).unwrap();
        state.open_popup(
            pop,
            UIPopupAnchor::Point([0.0, 0.0]),
            placement,
            UIPopupBehavior::menu(),
        );
        state.open_popup(
            dlg,
            UIPopupAnchor::Point([0.0, 0.0]),
            placement,
            UIPopupBehavior::modal(),
        );
    }
    ui_style_resolution_system(&mut pop_world);
    let pop_canvas = canvas(&pop_world, pop_entity);
    assert_eq!(pop_canvas.style(pop).z_index, acacia_ui_style::ZIndex::Integer(8));
    assert_eq!(pop_canvas.style(dlg).z_index, acacia_ui_style::ZIndex::Integer(9));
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
        assert!(state.layout_tree.layout(generated.taffy_node).width > 0.0);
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
        #s { overflow: scroll; width: 100px; height: 50px; }
        #s::-acacia-scrollbar { width: 12px; }
        #s::-acacia-scrollbar-track { background-color: #111111; }
        #s::-acacia-scrollbar-thumb { background-color: #888888; }
        #s::-acacia-scrollbar-button { width: 8px; height: 6px; color: #aaaaaa; }
        #s::-acacia-scrollbar-corner { background-color: #222222; }
    </style></head><body>
        <input id="f" type="text" placeholder="HI"></input><dialog></dialog><div id="s"></div>
    </body></html>"#;
    let (mut world, entity) = input_canvas(placeholder_markup, 200, 100);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);
    let field = node_index(&world, entity, "#f");
    assert_eq!(
        canvas(&world, entity)
            .view()
            .live_node(field)
            .unwrap()
            .state()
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
    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .live_node_mut(details)
        .unwrap()
        .remove_value("open");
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
        let picker = controls::select::popup(state.view(), select).unwrap();
        assert_eq!(state.style(picker).z_index, acacia_ui_style::ZIndex::Integer(9));
        let arrow = &state.geometry_cache.get(select).unwrap().control_rects;
        assert!(arrow.iter().any(|rect| near(rect.color, [1.0, 0.0, 0.0, 1.0])));
        let check = state
            .parts
            .get(alpha, acacia_ui_style::PseudoElement::Checkmark)
            .expect("an option resolves its ::checkmark");
        assert!((check.color.g - 1.0).abs() < 1e-3);
        assert_eq!(state.direct_text_content(shown).as_deref(), Some("Beta"));
    }
    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .live_node_mut(select)
        .unwrap()
        .set_selection(acacia_ui_mount::MountedSelection {
            index: None,
            keys: vec![acacia_ui_mount::UISelectionKey::Text("Alpha".to_owned())],
        });
    assert_eq!(
        canvas(&world, entity).direct_text_content(shown).as_deref(),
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
        assert_eq!(state.layout_rect(link).unwrap().width, 73.0, "{pseudo}");
        assert_eq!(state.layout_rect(plain).unwrap().width, 40.0, "{pseudo}");
    }
}

/// A range input draws its track, fill and thumb from `::slider-track`,
/// `::slider-fill` and `::slider-thumb`, and a progress bar its track and fill
/// from the first two.
fn a_slider_and_a_progress_bar_draw_their_parts() {
    let markup = r#"<!DOCTYPE html><html><head><style>
        html, body { margin: 0; display: flex; }
        #s, #p { width: 100px; height: 10px; }
        input::slider-track, progress::slider-track { background-color: #ff0000; }
        input::slider-fill, progress::slider-fill { background-color: #00ff00; }
        input::slider-thumb { width: 6px; height: 6px; background-color: #0000ff; }
    </style></head><body>
        <input id="s" type="range" min="0" max="100" value="25">
        <progress id="p" max="100" value="75"></progress>
    </body></html>"#;
    let near = |color: [f32; 4], want: [f32; 4]| color.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3);
    let (mut world, entity) = input_canvas(markup, 300, 100);
    let slider = node_index(&world, entity, "#s");
    let progress = node_index(&world, entity, "#p");
    ui_paint_system(&mut world);
    let state = canvas(&world, entity);
    let colored = |node: u32, want: [f32; 4]| {
        let geo = state.geometry_cache.get(node).unwrap();
        geo.control_rects
            .iter()
            .filter(|rect| near(rect.color, want))
            .map(|rect| rect.size)
            .chain(
                geo.control_parts
                    .iter()
                    .flat_map(|part| &part.geometry.rects)
                    .filter(|rect| near(rect.color, want))
                    .map(|rect| rect.size),
            )
            .collect::<Vec<_>>()
    };
    let red = [1.0, 0.0, 0.0, 1.0];
    let green = [0.0, 1.0, 0.0, 1.0];
    // The slider fills up to its 6px thumb's centre, which travels 3..97 of
    // the 100px track; the bar has no thumb and fills its fraction.
    for (node, fill_width) in [(slider, 3.0 + 94.0 * 0.25), (progress, 100.0 * 0.75)] {
        let track = colored(node, red);
        let fill = colored(node, green);
        assert_eq!((track.len(), fill.len()), (1, 1));
        assert_eq!(track[0][0], 100.0);
        assert!((fill[0][0] - fill_width).abs() < 0.5, "{fill:?}");
    }
    assert_eq!(colored(slider, [0.0, 0.0, 1.0, 1.0]), vec![[6.0, 6.0]]);
    assert!(colored(progress, [0.0, 0.0, 1.0, 1.0]).is_empty());
}

/// A `title` shows its text in an internal hint that takes the style of its
/// owner's `::-acacia-tooltip`, and a runtime write to the `title` rewrites
/// the hint.
fn a_title_shows_its_text_in_a_hint_styled_as_its_tooltip() {
    let (mut world, entity) = input_canvas(
        r##"<!DOCTYPE html><html><head><style>
#save::-acacia-tooltip { color: #ff0000; }
</style></head>
<body><button id="save" title="Save the scene">Save</button><button id="plain">Plain</button></body></html>"##,
        400,
        200,
    );
    let save = node_index(&world, entity, "#save");
    let plain = node_index(&world, entity, "#plain");
    let store = world.resource_mut::<UIDocumentStore>();
    let state = store.get_mut(entity).unwrap();
    let hint = state.tooltip_node(save).expect("a title owns a hint");
    assert_eq!(state.tooltip_node(plain), None, "no title, no hint");
    assert_eq!(state.view().text(hint), Some("Save the scene"));
    let color = state.view().style(hint).color;
    assert_eq!(
        [color.r, color.g, color.b],
        [1.0, 0.0, 0.0],
        "the owner's ::-acacia-tooltip rule"
    );
    assert!(state.live_node_mut(save).unwrap().set_value("title", "Store the scene"));
    assert_eq!(state.view().text(hint), Some("Store the scene"));
}

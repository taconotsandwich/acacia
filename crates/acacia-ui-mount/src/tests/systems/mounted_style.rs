

/// The HTML `hidden` attribute resolves through the user-agent stylesheet's
/// `[hidden]` rule, so setting it hides elements without an overriding author
/// `display` rule and clearing it restores their display without overriding
/// an author `display: none`.
#[test]
fn the_hidden_attribute_resolves_through_cascade_and_never_defeats_author_display() {
    use acacia_ui_style::Display;

    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
#hidden { display: none; }
#flexed { display: flex; }
</style></head><body><div id="panel"></div><div id="hidden"></div><div id="flexed"></div></body></html>"#,
    );
    let panel = state.query_selector(&world, "#panel").expect("panel");
    let hidden = state.query_selector(&world, "#hidden").expect("hidden");
    let flexed = state.query_selector(&world, "#flexed").expect("flexed");
    assert_eq!(state.style(&world, panel).display, Display::Block);

    assert!(state.set_hidden_slot(&mut world, panel, true));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, panel).display, Display::None);

    assert!(state.set_hidden_slot(&mut world, panel, false));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(
        state.style(&world, panel).display,
        Display::Block,
        "clearing hidden restores the element's resolved display"
    );

    assert!(
        !state.is_hidden_at(&world, hidden),
        "an element hidden by CSS does not carry the hidden attribute"
    );
    assert!(!state.set_hidden_slot(&mut world, hidden, false));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(
        state.style(&world, hidden).display,
        Display::None,
        "clearing hidden does not defeat an author display: none"
    );

    assert!(state.set_hidden_slot(&mut world, flexed, true));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(
        state.style(&world, flexed).display,
        Display::Flex,
        "author display beats UA [hidden] per standard CSS cascade"
    );
}

/// A closed popover or dialog is hidden by the user-agent sheet's rules, not by
/// a gate over the cascade: an author rule that sets its `display` shows it,
/// and one that does not leaves it hidden.
#[test]
fn a_closed_popup_is_hidden_by_the_user_agent_sheet_and_an_author_display_shows_it() {
    use acacia_ui_style::Display;

    let (world, state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
#shown-dialog, #shown-popover { display: flex; }
</style></head><body>
  <dialog id="plain-dialog"><div id="plain-dialog-child"></div></dialog>
  <dialog id="shown-dialog"><div id="shown-dialog-child"></div></dialog>
  <div id="plain-popover" popover="auto"></div>
  <div id="shown-popover" popover="manual"><div id="shown-popover-child"></div></div>
  <button id="titled" title="Hint">Go</button>
  <select id="sel"><option>One</option></select>
</body></html>"#,
    );
    let views = UIWorldViews::new(&world);
    let view = views.tree(&state);
    let node = |selector: &str| state.query_selector(&world, selector).expect(selector);
    for (selector, expected) in [
        ("#plain-dialog", Display::None),
        ("#plain-popover", Display::None),
        ("#shown-dialog", Display::Flex),
        ("#shown-popover", Display::Flex),
    ] {
        let idx = node(selector);
        assert_eq!(state.style(&world, idx).display, expected, "{selector}");
        assert_eq!(view.is_displayed(idx), expected != Display::None, "{selector}");
    }
    let tooltip = state
        .tooltip_node(&world, node("#titled"))
        .expect("a titled element owns a hint");
    let picker = crate::systems::controls::select::popup(view, node("#sel")).expect("picker");
    for internal in [tooltip, picker] {
        assert_eq!(state.style(&world, internal).display, Display::None);
        assert!(!view.is_displayed(internal));
    }
    let child = node("#shown-dialog-child");
    assert!(
        view.is_displayed(child),
        "what a shown closed popup holds is shown with it"
    );
    assert!(!view.is_displayed(node("#plain-dialog-child")));
}

/// A page that shows a popup only through `:open` or `:popover-open` is shown
/// while the popup is up and hidden again when it closes.
#[test]
fn opening_and_closing_toggles_a_popup_whose_page_selects_on_its_open_state() {
    use crate::{UIPopupAnchor, UIPopupBehavior};
    use acacia_ui_api::{UILengthPercentage, UIPopupAlignment, UIPopupPlacement, UIPopupSide};
    use acacia_ui_style::Display;

    let placement = UIPopupPlacement {
        side: UIPopupSide::Bottom,
        alignment: UIPopupAlignment::Start,
        offset: UILengthPercentage::ZERO,
    };
    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
dialog:open, [popover]:popover-open { display: flex; }
</style></head><body>
  <dialog id="dlg"></dialog>
  <menu id="pop" popover="auto"></menu>
</body></html>"#,
    );
    let dlg = state.query_selector(&world, "#dlg").unwrap();
    let pop = state.query_selector(&world, "#pop").unwrap();
    assert_eq!(state.style(&world, dlg).display, Display::None);
    assert_eq!(state.style(&world, pop).display, Display::None);

    state.open_popup(&mut world, dlg, UIPopupAnchor::Point([0.0, 0.0]), placement, UIPopupBehavior::menu());
    state.open_popup(&mut world, pop, UIPopupAnchor::Point([0.0, 0.0]), placement, UIPopupBehavior::menu());
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, dlg).display, Display::Flex);
    assert_eq!(state.style(&world, pop).display, Display::Flex);
    assert!(UIWorldViews::new(&world).tree(&state).is_displayed(dlg));
    assert!(UIWorldViews::new(&world).tree(&state).is_displayed(pop));

    state.close_popup(&mut world, dlg);
    state.close_popup(&mut world, pop);
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, dlg).display, Display::None);
    assert_eq!(state.style(&world, pop).display, Display::None);
    assert!(!UIWorldViews::new(&world).tree(&state).is_displayed(dlg));
    assert!(!UIWorldViews::new(&world).tree(&state).is_displayed(pop));
}

#[test]
fn has_restyles_relational_subjects_when_a_descendant_or_sibling_changes_state() {
    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
          #subject:has(.trigger:hover) { opacity: 0.5; }
          #before:has(+ #subject .trigger:focus) { opacity: 0.25; }
        </style></head><body>
          <div id="before"></div>
          <div id="subject"><button id="trigger" class="trigger">Go</button></div>
          <div id="outside"></div>
        </body></html>"#,
    );
    let [subject, before, trigger, outside] =
        ["#subject", "#before", "#trigger", "#outside"].map(|query| state.query_selector(&world, query).unwrap());

    for (flags, expected) in [
        (crate::PseudoState::HOVER | crate::PseudoState::FOCUS, [0.5, 0.25]),
        (crate::PseudoState::empty(), [1.0, 1.0]),
    ] {
        state.set_pseudo_state(&mut world, trigger, flags);
        crate::test_support::take();
        resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
        assert_eq!(
            [state.style(&world, subject).opacity, state.style(&world, before).opacity],
            expected
        );
        let work = crate::test_support::take();
        assert!(!work.contains(&crate::test_support::Work::Style(outside)));
    }
}

#[test]
fn changed_attributes_restyle_subjects_siblings_descendants_and_ua_rules() {
    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
          #subject:has([data-mode=on]) { opacity: 0.5; }
          [data-mode=on][aria-selected=true] + #after { opacity: 0.25; }
          [data-mode=on] span { opacity: 0.75; }
        </style></head><body>
          <div id="subject">
            <div id="trigger"><span id="child"></span></div>
            <div id="after"></div>
          </div>
          <div id="outside"></div>
        </body></html>"#,
    );
    let selectors = ["#subject", "#trigger", "#child", "#after", "#outside"];
    let [subject, trigger, child, after, outside] =
        selectors.map(|query| state.query_selector(&world, query).unwrap());
    for (name, value) in [("data-mode", "on"), ("aria-selected", "true"), ("dir", "rtl"), ("lang", "ar")] {
        assert!(state.set_value_slot(&mut world, trigger, name, value));
    }
    assert!(state.set_value_slot(&mut world, outside, "hidden", ""));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(
        [subject, child, after].map(|node| state.style(&world, node).opacity),
        [0.5, 0.75, 0.25]
    );
    assert_eq!(state.style(&world, child).direction, acacia_text::Direction::Rtl);
    assert_eq!(state.style(&world, child).language.as_deref(), Some("ar"));
    assert_eq!(state.style(&world, outside).display, acacia_ui_style::Display::None);

    assert!(state.set_value_slot(&mut world, trigger, "data-mode", "off"));
    assert!(state.set_value_slot(&mut world, outside, "hidden", "false"));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(
        [subject, child, after].map(|node| state.style(&world, node).opacity),
        [1.0; 3]
    );
    assert_eq!(state.style(&world, outside).display, acacia_ui_style::Display::Block);
}

/// An external stylesheet arrives long after the mount, and matches whatever it
/// matches: the restyle it triggers reaches nodes no narrow invalidation path
/// would have known to mark.
#[test]
fn an_arriving_external_stylesheet_restyles_a_node_nothing_else_would_have_marked() {
    let mut server = AssetServer::new();
    server.register_loader(crate::css_loader::CssLoader);
    let handle = server.load_from_bytes::<CascadingStyleSheets>(
        acacia_core::AssetId::new(),
        b"#deep { opacity: 0.25; }",
    );
    assert_eq!(handle.state(), acacia_core::AssetState::Loaded);

    let mut world = World::new();
    world.insert_resource(UIDocumentStore::new());
    let entity = world.spawn();
    let doc = crate::test_support::document(
        r#"<!DOCTYPE html><html><body><div><div><span id="deep"></span></div></div></body></html>"#,
    );
    let mut state = crate::test_support::systems::build_test_state_on(&mut world, entity, &doc, None);
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    let deep = state.query_selector(&world, "#deep").expect("deep");
    assert_eq!(state.style(&world, deep).opacity, 1.0);
    let all: Vec<Entity> = UIWorldViews::new(&world).tree(&state).pre_order().collect();
    for node in all {
        state.clear_dirty(&mut world, node, DirtyFlags::all());
    }
    state.css_handles.push(handle);
    world
        .resource_mut::<UIDocumentStore>()
        .insert(entity, state);

    ui_css_restyle_system(&mut world);

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        assert!(
            UIWorldViews::new(world)
                .tree(state)
                .dirty(deep)
                .contains(DirtyFlags::STYLE_DIRTY),
            "a sheet that matches anything must reach every node it could match"
        );
        resolve_styles_for_canvas(world, state, MediaEnvironment::default(), 0.0);
        assert_eq!(state.style(world, deep).opacity, 0.25);
    });
}

#[test]
fn invalidation_restyles_inherited_disabled_readonly_min_max_and_preserves_default() {
    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
            button:enabled { opacity: 1; }
            button:disabled { opacity: 0.4; }
            #num:read-write { opacity: 0.9; }
            #num:read-only { opacity: 0.5; }
            #num:in-range { z-index: 1; }
            #num:out-of-range { z-index: 9; }
            #chk:checked { opacity: 0.6; }
            #chk:default { z-index: 3; }
        </style></head><body>
            <fieldset id="fs"><button id="btn">Go</button></fieldset>
            <input id="num" type="number" min="0" max="10" value="5">
            <input id="chk" type="checkbox" checked>
        </body></html>"#,
    );
    let fs = state.query_selector(&world, "#fs").unwrap();
    let btn = state.query_selector(&world, "#btn").unwrap();
    let num = state.query_selector(&world, "#num").unwrap();
    let chk = state.query_selector(&world, "#chk").unwrap();

    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, btn).opacity, 1.0);
    assert_eq!(state.style(&world, num).opacity, 0.9);
    assert_eq!(state.style(&world, num).z_index, acacia_ui_style::ZIndex::Integer(1));
    assert_eq!(state.style(&world, chk).opacity, 0.6);
    assert_eq!(state.style(&world, chk).z_index, acacia_ui_style::ZIndex::Integer(3));

    // Enabling `disabled` on <fieldset> dirties its descendant <button>.
    state.set_value_slot(&mut world, fs, "disabled", "true");
    assert!(UIWorldViews::new(&world).tree(&state).dirty(btn).contains(DirtyFlags::STYLE_DIRTY));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, btn).opacity, 0.4);

    // Toggling `readonly` and `max` dirties #num.
    state.set_value_slot(&mut world, num, "readonly", "true");
    state.set_value_slot(&mut world, num, "max", "3");
    assert!(UIWorldViews::new(&world).tree(&state).dirty(num).contains(DirtyFlags::STYLE_DIRTY));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, num).opacity, 0.5);
    assert_eq!(state.style(&world, num).z_index, acacia_ui_style::ZIndex::Integer(9));

    // Typing an in-range number back into #num restyles it to :in-range.
    assert_eq!(state.write_text_slot(&mut world, num, "2"), Ok(true));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, num).z_index, acacia_ui_style::ZIndex::Integer(1));

    // Unchecking #chk removes :checked while :default continues to match.
    state.set_value_slot(&mut world, chk, "checked", "false");
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, chk).opacity, 1.0);
    assert_eq!(state.style(&world, chk).z_index, acacia_ui_style::ZIndex::Integer(3));
}

#[test]
fn open_popover_open_and_modal_restyle_on_state_and_popup_transitions() {
    use crate::{UIPopupAnchor, UIPopupBehavior};
    use acacia_ui_api::{UILengthPercentage, UIPopupAlignment, UIPopupPlacement, UIPopupSide};

    let placement = UIPopupPlacement {
        side: UIPopupSide::Bottom,
        alignment: UIPopupAlignment::Start,
        offset: UILengthPercentage::ZERO,
    };

    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
            details, dialog, div, select { z-index: 1; opacity: 1; }
            details:open { z-index: 2; }
            dialog:open { z-index: 3; }
            dialog:modal { opacity: 0.5; }
            [popover]:popover-open { z-index: 4; }
            select:open { z-index: 5; }
            select:open option { opacity: 0.3; }
        </style></head><body>
            <details id="det"><summary>S</summary><div>Body</div></details>
            <dialog id="dlg">Modal</dialog>
            <div id="pop" popover="auto" open="true">Pop</div>
            <select id="sel"><option id="opt" selected>One</option></select>
        </body></html>"#,
    );
    let det = state.query_selector(&world, "#det").unwrap();
    let dlg = state.query_selector(&world, "#dlg").unwrap();
    let pop = state.query_selector(&world, "#pop").unwrap();
    let sel = state.query_selector(&world, "#sel").unwrap();
    let opt = state.query_selector(&world, "#opt").unwrap();
    let picker = crate::systems::controls::select::popup(UIWorldViews::new(&world).tree(&state), sel).unwrap();

    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, det).z_index, acacia_ui_style::ZIndex::Integer(1));
    assert_eq!(state.style(&world, dlg).z_index, acacia_ui_style::ZIndex::Integer(1));
    assert_eq!(state.style(&world, pop).z_index, acacia_ui_style::ZIndex::Integer(1));
    assert_eq!(state.style(&world, sel).z_index, acacia_ui_style::ZIndex::Integer(1));

    state.set_value_slot(&mut world, det, "open", "true");
    state.open_popup(&mut world, dlg, UIPopupAnchor::Point([0.0, 0.0]), placement, UIPopupBehavior::menu());
    state.open_popup(&mut world, pop, UIPopupAnchor::Point([0.0, 0.0]), placement, UIPopupBehavior::menu());
    state.open_popup_owned(
        &mut world,
        picker,
        UIPopupAnchor::Element(sel),
        placement,
        UIPopupBehavior::menu(),
        Some(sel),
    );
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, det).z_index, acacia_ui_style::ZIndex::Integer(2));
    assert_eq!(state.style(&world, dlg).z_index, acacia_ui_style::ZIndex::Integer(3));
    assert_eq!(state.style(&world, dlg).opacity, 1.0);
    assert_eq!(state.style(&world, pop).z_index, acacia_ui_style::ZIndex::Integer(4));
    assert_eq!(state.style(&world, sel).z_index, acacia_ui_style::ZIndex::Integer(5));
    assert_eq!(state.style(&world, opt).opacity, 0.3);

    // Promoting #dlg to modal restyles `:modal` even though `:open` stays true.
    state.open_popup(&mut world, dlg, UIPopupAnchor::Point([0.0, 0.0]), placement, UIPopupBehavior::modal());
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, dlg).opacity, 0.5);

    state.close_popup(&mut world, dlg);
    state.close_popup(&mut world, pop);
    state.close_popup(&mut world, picker);
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, dlg).z_index, acacia_ui_style::ZIndex::Integer(1));
    assert_eq!(state.style(&world, dlg).opacity, 1.0);
    assert_eq!(state.style(&world, pop).z_index, acacia_ui_style::ZIndex::Integer(1));
    assert_eq!(state.style(&world, sel).z_index, acacia_ui_style::ZIndex::Integer(1));
    assert_eq!(state.style(&world, opt).opacity, 1.0);
}

/// A `::picker(select)` rule reads the select before the pseudo-element and
/// the picker after it, so a change on either side restyles the picker.
#[test]
fn picker_rules_restyle_the_picker_when_its_select_or_the_picker_changes() {
    use crate::{UIPopupAnchor, UIPopupBehavior};
    use acacia_ui_api::{UILengthPercentage, UIPopupAlignment, UIPopupPlacement, UIPopupSide};
    use acacia_ui_style::ZIndex;

    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
            select.fancy::picker(select) { opacity: 0.5; }
            select:open::picker(select) { z-index: 2; }
            select::picker(select):hover { z-index: 3; }
        </style></head><body><select id="sel"><option>One</option></select></body></html>"#,
    );
    let sel = state.query_selector(&world, "#sel").unwrap();
    let picker = crate::systems::controls::select::popup(UIWorldViews::new(&world).tree(&state), sel).unwrap();
    assert_eq!(state.style(&world, picker).opacity, 1.0);
    assert_eq!(state.style(&world, picker).z_index, ZIndex::Auto);

    assert!(state.write_class_slot(&mut world, sel, "fancy", true));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, picker).opacity, 0.5);

    let placement = UIPopupPlacement {
        side: UIPopupSide::Bottom,
        alignment: UIPopupAlignment::Start,
        offset: UILengthPercentage::ZERO,
    };
    state.open_popup_owned(
        &mut world,
        picker,
        UIPopupAnchor::Element(sel),
        placement,
        UIPopupBehavior::menu(),
        Some(sel),
    );
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, picker).z_index, ZIndex::Integer(2));

    state.set_pseudo_state(&mut world, picker, crate::PseudoState::HOVER);
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, picker).z_index, ZIndex::Integer(3));
}

/// `:default` reads an input's `type`, so writing one restyles the elements
/// whose selectors asked about it, a `:has()` subject included.
#[test]
fn a_type_write_restyles_default_readers() {
    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
            #box:has(input:default) { opacity: 0.5; }
        </style></head><body><div id="box"><input id="chk" type="checkbox" checked></div></body></html>"#,
    );
    let [boxed, chk] = ["#box", "#chk"].map(|query| state.query_selector(&world, query).unwrap());
    assert_eq!(state.style(&world, boxed).opacity, 0.5);

    assert!(state.set_value_slot(&mut world, chk, "type", "text"));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, boxed).opacity, 1.0);
}

/// The hint a `title` owns uses the built-in UA tooltip style and opens/closes
/// with `:open`.
#[test]
fn a_closed_title_hint_is_hidden_by_the_user_agent_sheet() {
    use crate::{UIPopupAnchor, UIPopupBehavior};
    use acacia_ui_api::{UILengthPercentage, UIPopupAlignment, UIPopupPlacement, UIPopupSide};
    use acacia_ui_style::Display;

    let placement = UIPopupPlacement {
        side: UIPopupSide::Top,
        alignment: UIPopupAlignment::Center,
        offset: UILengthPercentage::ZERO,
    };
    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><body>
  <button id="plain" title="Plain">Plain</button>
</body></html>"#,
    );
    let plain = state.query_selector(&world, "#plain").unwrap();
    let plain_hint = state.tooltip_node(&world, plain).expect("a title owns a hint");
    assert_eq!(state.style(&world, plain_hint).display, Display::None);

    assert!(state.open_popup(
        &mut world,
        plain_hint,
        UIPopupAnchor::Element(plain),
        placement,
        UIPopupBehavior::menu()
    ));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, plain_hint).display, Display::Block);

    assert!(state.close_popup(&mut world, plain_hint));
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(&world, plain_hint).display, Display::None);
}

/// Opening a popup sets its `open` attribute and closing takes it away, as
/// the document does, so a page that selects on `[open]` follows the popup
/// and a dialog the document wrote open stays closed once it is closed.
#[test]
fn closing_a_popup_removes_its_open_attribute_and_opening_sets_it() {
    use crate::{UIPopupAnchor, UIPopupBehavior};
    use acacia_ui_api::{UILengthPercentage, UIPopupAlignment, UIPopupPlacement, UIPopupSide};

    let placement = UIPopupPlacement {
        side: UIPopupSide::Bottom,
        alignment: UIPopupAlignment::Start,
        offset: UILengthPercentage::ZERO,
    };
    let (mut world, mut state) = resolved(
        r#"<!DOCTYPE html><html><head><style>
dialog[open] { opacity: 0.5; }
</style></head><body>
  <dialog id="plain"></dialog>
  <dialog id="written" open></dialog>
</body></html>"#,
    );
    let [plain, written] = ["#plain", "#written"].map(|query| state.query_selector(&world, query).unwrap());
    assert_eq!(UIWorldViews::new(&world).tree(&state).value(plain, "open"), None);
    assert_eq!(state.style(&world, plain).opacity, 1.0);
    assert_eq!(state.style(&world, written).opacity, 0.5);

    for dialog in [plain, written] {
        state.open_popup(&mut world, dialog, UIPopupAnchor::Point([0.0, 0.0]), placement, UIPopupBehavior::menu());
        assert!(UIWorldViews::new(&world).tree(&state).value(dialog, "open").is_some());
    }
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(
        [plain, written].map(|dialog| state.style(&world, dialog).opacity),
        [0.5, 0.5]
    );

    for dialog in [plain, written] {
        assert!(state.close_popup(&mut world, dialog));
        let views = UIWorldViews::new(&world);
        let view = views.tree(&state);
        assert_eq!(view.value(dialog, "open"), None);
        assert!(!view.attributes(dialog).iter().any(|(name, _)| name == "open"));
    }
    resolve_styles_for_canvas(&mut world, &mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(
        [plain, written].map(|dialog| state.style(&world, dialog).opacity),
        [1.0, 1.0]
    );
}

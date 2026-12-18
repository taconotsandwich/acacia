

/// The runtime visibility gate is resolved with the styles rather than beside
/// them: closing it is `display: none` for every pass that reads display, and
/// opening it hands the element back to what the author wrote -- including a
/// `display: none` the gate never had anything to do with.
#[test]
fn the_runtime_visibility_gate_is_display_none_and_never_defeats_the_author() {
    use acacia_ui_style::Display;

    let mut state = resolved(
        r#"<!DOCTYPE html><html><head><style>
#hidden { display: none; }
</style></head><body><div id="panel"></div><div id="hidden"></div></body></html>"#,
    );
    let panel = state.dom().query_selector("#panel").expect("panel");
    let hidden = state.dom().query_selector("#hidden").expect("hidden");
    assert_eq!(state.style(panel).display, Display::Block);

    assert!(state.live_node_mut(panel).unwrap().set_visible(false));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(panel).display, Display::None);

    assert!(state.live_node_mut(panel).unwrap().set_visible(true));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(
        state.style(panel).display,
        Display::Block,
        "opening the gate removes the gate and nothing else"
    );

    assert!(
        state.is_visible_at(hidden),
        "an element the author hid was never gated"
    );
    assert!(!state.live_node_mut(hidden).unwrap().set_visible(true));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(
        state.style(hidden).display,
        Display::None,
        "an open gate is not a claim that the element is shown"
    );
}

/// A closed popover or dialog is hidden by the user-agent sheet's rules, not by
/// a gate over the cascade: an author rule that sets its `display` shows it,
/// and one that does not leaves it hidden.
#[test]
fn a_closed_popup_is_hidden_by_the_user_agent_sheet_and_an_author_display_shows_it() {
    use acacia_ui_style::Display;

    let state = resolved(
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
    let node = |state: &MountedUIInstance, selector: &str| state.dom().query_selector(selector).expect(selector);
    for (selector, expected) in [
        ("#plain-dialog", Display::None),
        ("#plain-popover", Display::None),
        ("#shown-dialog", Display::Flex),
        ("#shown-popover", Display::Flex),
    ] {
        let idx = node(&state, selector);
        assert_eq!(state.style(idx).display, expected, "{selector}");
        assert_eq!(state.view().is_displayed(idx), expected != Display::None, "{selector}");
    }
    let tooltip = state.tooltip_node(node(&state, "#titled")).expect("a titled element owns a hint");
    let picker = crate::systems::controls::select::popup(state.view(), node(&state, "#sel")).expect("picker");
    for internal in [tooltip, picker] {
        assert_eq!(state.style(internal).display, Display::None);
        assert!(!state.view().is_displayed(internal));
    }
    let child = node(&state, "#shown-dialog-child");
    assert!(
        state.view().is_displayed(child),
        "what a shown closed popup holds is shown with it"
    );
    assert!(!state.view().is_displayed(node(&state, "#plain-dialog-child")));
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
    let mut state = resolved(
        r#"<!DOCTYPE html><html><head><style>
dialog:open, [popover]:popover-open { display: flex; }
</style></head><body>
  <dialog id="dlg"></dialog>
  <menu id="pop" popover="auto"></menu>
</body></html>"#,
    );
    let dlg = state.dom().query_selector("#dlg").unwrap();
    let pop = state.dom().query_selector("#pop").unwrap();
    assert_eq!(state.style(dlg).display, Display::None);
    assert_eq!(state.style(pop).display, Display::None);

    state.open_popup(dlg, UIPopupAnchor::Point([0.0, 0.0]), placement, UIPopupBehavior::menu());
    state.open_popup(pop, UIPopupAnchor::Point([0.0, 0.0]), placement, UIPopupBehavior::menu());
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(dlg).display, Display::Flex);
    assert_eq!(state.style(pop).display, Display::Flex);
    assert!(state.view().is_displayed(dlg));
    assert!(state.view().is_displayed(pop));

    state.close_popup(dlg);
    state.close_popup(pop);
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(dlg).display, Display::None);
    assert_eq!(state.style(pop).display, Display::None);
    assert!(!state.view().is_displayed(dlg));
    assert!(!state.view().is_displayed(pop));
}

#[test]
fn has_restyles_relational_subjects_when_a_descendant_or_sibling_changes_state() {
    let mut state = resolved(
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
        ["#subject", "#before", "#trigger", "#outside"].map(|query| state.dom().query_selector(query).unwrap());

    for (flags, expected) in [
        (crate::PseudoState::HOVER | crate::PseudoState::FOCUS, [0.5, 0.25]),
        (crate::PseudoState::empty(), [1.0, 1.0]),
    ] {
        state.live_node_mut(trigger).unwrap().set_pseudo_state(flags);
        crate::test_support::take();
        resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
        assert_eq!([state.style(subject).opacity, state.style(before).opacity], expected);
        let work = crate::test_support::take();
        assert!(!work.contains(&crate::test_support::Work::Style(outside)));
    }
}

#[test]
fn changed_attributes_restyle_subjects_siblings_descendants_and_ua_rules() {
    let mut state = resolved(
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
    let [subject, trigger, child, after, outside] = selectors.map(|query| state.dom().query_selector(query).unwrap());
    let mut node = state.live_node_mut(trigger).unwrap();
    for (name, value) in [("data-mode", "on"), ("aria-selected", "true"), ("dir", "rtl"), ("lang", "ar")] {
        assert!(node.set_value(name, value));
    }
    assert!(state.live_node_mut(outside).unwrap().set_value("hidden", ""));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!([subject, child, after].map(|node| state.style(node).opacity), [0.5, 0.75, 0.25]);
    assert_eq!(state.style(child).direction, acacia_ui_style::Direction::Rtl);
    assert_eq!(state.style(child).language.as_deref(), Some("ar"));
    assert_eq!(state.style(outside).display, acacia_ui_style::Display::None);

    assert!(state.live_node_mut(trigger).unwrap().set_value("data-mode", "off"));
    assert!(state.live_node_mut(outside).unwrap().set_value("hidden", "false"));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!([subject, child, after].map(|node| state.style(node).opacity), [1.0; 3]);
    assert_eq!(state.style(outside).display, acacia_ui_style::Display::Block);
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
    let mut state =
        resolved(r#"<!DOCTYPE html><html><body><div><div><span id="deep"></span></div></div></body></html>"#);
    let deep = state.dom().query_selector("#deep").expect("deep");
    assert_eq!(state.style(deep).opacity, 1.0);
    state.for_each_live_node_mut(|mut node| {
        node.clear_dirty(DirtyFlags::all());
    });
    state.css_handles.push(handle);
    world
        .resource_mut::<UIDocumentStore>()
        .insert(entity, state);

    ui_css_restyle_system(&mut world);

    let store = world.resource_mut::<UIDocumentStore>();
    let state = store.get_mut(entity).expect("mounted canvas");
    assert!(
        state
            .view()
            .live_node(deep)
            .unwrap()
            .state()
            .dirty
            .contains(DirtyFlags::STYLE_DIRTY),
        "a sheet that matches anything must reach every node it could match"
    );
    resolve_styles_for_canvas(state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(deep).opacity, 0.25);
}

#[test]
fn invalidation_restyles_inherited_disabled_readonly_min_max_and_preserves_default() {
    let mut state = resolved(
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
    let fs = state.dom().query_selector("#fs").unwrap();
    let btn = state.dom().query_selector("#btn").unwrap();
    let num = state.dom().query_selector("#num").unwrap();
    let chk = state.dom().query_selector("#chk").unwrap();

    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(btn).opacity, 1.0);
    assert_eq!(state.style(num).opacity, 0.9);
    assert_eq!(state.style(num).z_index, acacia_ui_style::ZIndex::Integer(1));
    assert_eq!(state.style(chk).opacity, 0.6);
    assert_eq!(state.style(chk).z_index, acacia_ui_style::ZIndex::Integer(3));

    // Enabling `disabled` on <fieldset> dirties its descendant <button>.
    state.live_node_mut(fs).unwrap().set_value("disabled", "true");
    assert!(state.view().live_node(btn).unwrap().state().dirty.contains(DirtyFlags::STYLE_DIRTY));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(btn).opacity, 0.4);

    // Toggling `readonly` and `max` dirties #num.
    state.live_node_mut(num).unwrap().set_value("readonly", "true");
    state.live_node_mut(num).unwrap().set_value("max", "3");
    assert!(state.view().live_node(num).unwrap().state().dirty.contains(DirtyFlags::STYLE_DIRTY));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(num).opacity, 0.5);
    assert_eq!(state.style(num).z_index, acacia_ui_style::ZIndex::Integer(9));

    // Typing an in-range number back into #num restyles it to :in-range.
    assert_eq!(state.live_node_mut(num).unwrap().write_text("2"), Ok(true));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(num).z_index, acacia_ui_style::ZIndex::Integer(1));

    // Unchecking #chk removes :checked while :default continues to match.
    state.live_node_mut(chk).unwrap().set_value("checked", "false");
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(chk).opacity, 1.0);
    assert_eq!(state.style(chk).z_index, acacia_ui_style::ZIndex::Integer(3));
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

    let mut state = resolved(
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
    let det = state.dom().query_selector("#det").unwrap();
    let dlg = state.dom().query_selector("#dlg").unwrap();
    let pop = state.dom().query_selector("#pop").unwrap();
    let sel = state.dom().query_selector("#sel").unwrap();
    let opt = state.dom().query_selector("#opt").unwrap();
    let picker = crate::systems::controls::select::popup(state.view(), sel).unwrap();

    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(det).z_index, acacia_ui_style::ZIndex::Integer(1));
    assert_eq!(state.style(dlg).z_index, acacia_ui_style::ZIndex::Integer(1));
    assert_eq!(state.style(pop).z_index, acacia_ui_style::ZIndex::Integer(1));
    assert_eq!(state.style(sel).z_index, acacia_ui_style::ZIndex::Integer(1));

    state.live_node_mut(det).unwrap().set_value("open", "true");
    state.open_popup(dlg, UIPopupAnchor::Point([0.0, 0.0]), placement, UIPopupBehavior::menu());
    state.open_popup(pop, UIPopupAnchor::Point([0.0, 0.0]), placement, UIPopupBehavior::menu());
    state.open_popup_owned(
        picker,
        UIPopupAnchor::Element(sel),
        placement,
        UIPopupBehavior::menu(),
        Some(sel),
    );
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(det).z_index, acacia_ui_style::ZIndex::Integer(2));
    assert_eq!(state.style(dlg).z_index, acacia_ui_style::ZIndex::Integer(3));
    assert_eq!(state.style(dlg).opacity, 1.0);
    assert_eq!(state.style(pop).z_index, acacia_ui_style::ZIndex::Integer(4));
    assert_eq!(state.style(sel).z_index, acacia_ui_style::ZIndex::Integer(5));
    assert_eq!(state.style(opt).opacity, 0.3);

    // Promoting #dlg to modal restyles `:modal` even though `:open` stays true.
    state.open_popup(dlg, UIPopupAnchor::Point([0.0, 0.0]), placement, UIPopupBehavior::modal());
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(dlg).opacity, 0.5);

    state.close_popup(dlg);
    state.close_popup(pop);
    state.close_popup(picker);
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(dlg).z_index, acacia_ui_style::ZIndex::Integer(1));
    assert_eq!(state.style(dlg).opacity, 1.0);
    assert_eq!(state.style(pop).z_index, acacia_ui_style::ZIndex::Integer(1));
    assert_eq!(state.style(sel).z_index, acacia_ui_style::ZIndex::Integer(1));
    assert_eq!(state.style(opt).opacity, 1.0);
}

/// A `::picker(select)` rule reads the select before the pseudo-element and
/// the picker after it, so a change on either side restyles the picker.
#[test]
fn picker_rules_restyle_the_picker_when_its_select_or_the_picker_changes() {
    use crate::{UIPopupAnchor, UIPopupBehavior};
    use acacia_ui_api::{UILengthPercentage, UIPopupAlignment, UIPopupPlacement, UIPopupSide};
    use acacia_ui_style::ZIndex;

    let mut state = resolved(
        r#"<!DOCTYPE html><html><head><style>
            select.fancy::picker(select) { opacity: 0.5; }
            select:open::picker(select) { z-index: 2; }
            select::picker(select):hover { z-index: 3; }
        </style></head><body><select id="sel"><option>One</option></select></body></html>"#,
    );
    let sel = state.dom().query_selector("#sel").unwrap();
    let picker = crate::systems::controls::select::popup(state.view(), sel).unwrap();
    assert_eq!(state.style(picker).opacity, 1.0);
    assert_eq!(state.style(picker).z_index, ZIndex::Auto);

    assert!(state.live_node_mut(sel).unwrap().write_class("fancy", true));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(picker).opacity, 0.5);

    let placement = UIPopupPlacement {
        side: UIPopupSide::Bottom,
        alignment: UIPopupAlignment::Start,
        offset: UILengthPercentage::ZERO,
    };
    state.open_popup_owned(
        picker,
        UIPopupAnchor::Element(sel),
        placement,
        UIPopupBehavior::menu(),
        Some(sel),
    );
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(picker).z_index, ZIndex::Integer(2));

    state.live_node_mut(picker).unwrap().set_pseudo_state(crate::PseudoState::HOVER);
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(picker).z_index, ZIndex::Integer(3));
}

/// `:default` reads an input's `type`, so writing one restyles the elements
/// whose selectors asked about it, a `:has()` subject included.
#[test]
fn a_type_write_restyles_default_readers() {
    let mut state = resolved(
        r#"<!DOCTYPE html><html><head><style>
            #box:has(input:default) { opacity: 0.5; }
        </style></head><body><div id="box"><input id="chk" type="checkbox" checked></div></body></html>"#,
    );
    let [boxed, chk] = ["#box", "#chk"].map(|query| state.dom().query_selector(query).unwrap());
    assert_eq!(state.style(boxed).opacity, 0.5);

    assert!(state.live_node_mut(chk).unwrap().set_value("type", "text"));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(boxed).opacity, 1.0);
}

/// The hint a `title` owns is styled as its owner's `::-acacia-tooltip`, and
/// the user-agent sheet hides it by that owner's `:open` like any other closed
/// popup: a page that sets its `display` shows it, and opening and closing
/// the hint shows and hides it.
#[test]
fn a_closed_title_hint_is_hidden_by_the_user_agent_sheet_and_an_author_rule_shows_it() {
    use crate::{UIPopupAnchor, UIPopupBehavior};
    use acacia_ui_api::{UILengthPercentage, UIPopupAlignment, UIPopupPlacement, UIPopupSide};
    use acacia_ui_style::Display;

    let placement = UIPopupPlacement {
        side: UIPopupSide::Top,
        alignment: UIPopupAlignment::Center,
        offset: UILengthPercentage::ZERO,
    };
    let mut state = resolved(
        r#"<!DOCTYPE html><html><head><style>
#shown::-acacia-tooltip { display: flex; }
</style></head><body>
  <button id="plain" title="Plain">Plain</button>
  <button id="shown" title="Shown">Shown</button>
</body></html>"#,
    );
    let [plain, shown] = ["#plain", "#shown"].map(|query| state.dom().query_selector(query).unwrap());
    let [plain_hint, shown_hint] = [plain, shown].map(|owner| state.tooltip_node(owner).expect("a title owns a hint"));
    assert_eq!(state.style(plain_hint).display, Display::None);
    assert_eq!(state.style(shown_hint).display, Display::Flex, "a rule of the page shows it closed");

    for (owner, hint, up) in [(plain, plain_hint, Display::Block), (shown, shown_hint, Display::Flex)] {
        assert!(state.open_popup(hint, UIPopupAnchor::Element(owner), placement, UIPopupBehavior::menu()));
        resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
        assert_eq!(state.style(hint).display, up);
    }
    assert!(state.close_popup(plain_hint));
    assert!(state.close_popup(shown_hint));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(plain_hint).display, Display::None);
    assert_eq!(state.style(shown_hint).display, Display::Flex);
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
    let mut state = resolved(
        r#"<!DOCTYPE html><html><head><style>
dialog[open] { opacity: 0.5; }
</style></head><body>
  <dialog id="plain"></dialog>
  <dialog id="written" open></dialog>
</body></html>"#,
    );
    let [plain, written] = ["#plain", "#written"].map(|query| state.dom().query_selector(query).unwrap());
    assert_eq!(state.view().value(plain, "open"), None);
    assert_eq!(state.style(plain).opacity, 1.0);
    assert_eq!(state.style(written).opacity, 0.5);

    for dialog in [plain, written] {
        state.open_popup(dialog, UIPopupAnchor::Point([0.0, 0.0]), placement, UIPopupBehavior::menu());
        assert!(state.view().value(dialog, "open").is_some());
    }
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!([plain, written].map(|dialog| state.style(dialog).opacity), [0.5, 0.5]);

    for dialog in [plain, written] {
        assert!(state.close_popup(dialog));
        assert_eq!(state.view().value(dialog, "open"), None);
        assert!(!state.view().attributes(dialog).iter().any(|(name, _)| name == "open"));
    }
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!([plain, written].map(|dialog| state.style(dialog).opacity), [1.0, 1.0]);
}

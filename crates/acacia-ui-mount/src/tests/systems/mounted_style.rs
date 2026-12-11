

/// The runtime visibility gate is resolved with the styles rather than beside
/// them: closing it is `display: none` for every pass that reads display, and
/// opening it hands the element back to what the author wrote -- including a
/// `display: none` the gate never had anything to do with.
#[test]
fn the_runtime_visibility_gate_is_display_none_and_never_defeats_the_author() {
    use acacia_ui_style::Display;

    let mut state = resolved(
        r#"<html><head><style>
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

/// A runtime override is a specified value in the cascade, not a patch applied
/// after it: a restyle something else triggered resolves it again rather than
/// dropping it.
#[test]
fn a_runtime_style_override_survives_a_restyle_something_else_triggered() {
    let mut state = resolved(
        r#"<html><head><style>
#panel { opacity: 0.25; }
.lit { width: 7px; }
</style></head><body><div id="panel"></div></body></html>"#,
    );
    let panel = state.dom().query_selector("#panel").expect("panel");
    assert_eq!(state.style(panel).opacity, 0.25);

    assert_eq!(
        state
            .live_node_mut(panel)
            .unwrap()
            .write_style(mounted_longhand("opacity"), &number_value(0.75), &[]),
        Ok(true)
    );
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(panel).opacity, 0.75);

    assert!(state.live_node_mut(panel).unwrap().write_class("lit", true));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);

    assert_eq!(
        state.style(panel).width,
        acacia_ui_style::LengthPercentageAuto::Px(7.0),
        "the class the runtime added matches its rule"
    );
    assert_eq!(
        state.style(panel).opacity,
        0.75,
        "and the override is still the value that wins"
    );
}

/// Clearing an override hands the longhand back to the cascade. The authored
/// inline value is still there to win it, because an override never wrote over
/// it in the first place.
#[test]
fn clearing_an_override_falls_back_to_the_cascade_and_the_authored_inline_value() {
    let mut state = resolved(
        r#"<html><head><style>
#panel { opacity: 0.25; }
</style></head><body><div id="panel" style="opacity: 0.5"></div></body></html>"#,
    );
    let panel = state.dom().query_selector("#panel").expect("panel");
    assert_eq!(
        state.style(panel).opacity,
        0.5,
        "an authored inline declaration outranks a rule that matches"
    );

    assert_eq!(
        state
            .live_node_mut(panel)
            .unwrap()
            .write_style(mounted_longhand("opacity"), &number_value(0.75), &[]),
        Ok(true)
    );
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(panel).opacity, 0.75);

    assert_eq!(
        state
            .live_node_mut(panel)
            .unwrap()
            .clear_style(mounted_longhand("opacity")),
        Ok(true)
    );
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(
        state.style(panel).opacity,
        0.5,
        "what the author wrote inline is intact and wins again"
    );
    assert!(!state.dom().nodes[panel as usize].inline_style.is_empty());
}

/// A runtime override is the last word: it outranks even an `!important`
/// author declaration of the same longhand.
#[test]
fn a_runtime_override_outranks_an_important_author_declaration() {
    let mut state = resolved(
        r#"<html><head><style>
#panel { opacity: 0.25 !important; }
</style></head><body><div id="panel" style="opacity: 0.5"></div></body></html>"#,
    );
    let panel = state.dom().query_selector("#panel").expect("panel");
    assert_eq!(
        state.style(panel).opacity,
        0.25,
        "an important author rule outranks an authored inline value"
    );

    assert_eq!(
        state
            .live_node_mut(panel)
            .unwrap()
            .write_style(mounted_longhand("opacity"), &number_value(0.75), &[]),
        Ok(true)
    );
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);

    assert_eq!(state.style(panel).opacity, 0.75);
}

/// A runtime override is settled where it is written, so what a caller may
/// write is exactly what the cascade can resolve without the element: a length
/// whose meaning depends on the element it lands on is refused at the write,
/// while the same length authored inline on a twin is still read against that
/// twin when it wins.
#[test]
fn an_override_refuses_a_unit_whose_meaning_depends_on_the_element() {
    let mut state = resolved(
        r#"<html><head><style>
#panel, #twin { font-size: 10px; --brand: 4px; }
</style></head><body>
<div id="panel"></div>
<div id="twin" style="width: 1.5em; height: var(--brand)"></div>
</body></html>"#,
    );
    let panel = state.dom().query_selector("#panel").expect("panel");
    let twin = state.dom().query_selector("#twin").expect("twin");

    // The ABI can spell `em`; this runtime cannot store one, so the write is
    // refused rather than stored and dropped when it wins.
    let em = acacia_ui_api::UiLengthPercentage {
        value: 1.5,
        unit: acacia_ui_api::UiLengthPercentageUnit::Em,
    };
    assert_eq!(
        state
            .live_node_mut(panel)
            .unwrap()
            .write_style(mounted_longhand("width"), &length_value(em), &[]),
        Err(crate::mounted::UiHandleRefusal::UnsupportedValue)
    );
    assert!(
        state.view().presentation(panel).is_empty(),
        "a refused write stores nothing"
    );

    // What the runtime can spell it writes, and the twin's authored `em` is
    // still read against the twin.
    assert_eq!(
        state
            .live_node_mut(panel)
            .unwrap()
            .write_style(mounted_longhand("width"), &px_value(15.0), &[]),
        Ok(true)
    );
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);

    assert_eq!(
        state.style(panel).width,
        acacia_ui_style::LengthPercentageAuto::Px(15.0)
    );
    assert_eq!(state.style(panel).width, state.style(twin).width);

    // The element's own font size moves what `em` is worth on the twin, and
    // leaves the written override alone.
    assert_eq!(
        state
            .live_node_mut(twin)
            .unwrap()
            .write_style(mounted_longhand("font-size"), &px_value(20.0), &[]),
        Ok(true)
    );
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);

    assert_eq!(
        state.style(twin).width,
        acacia_ui_style::LengthPercentageAuto::Px(30.0),
        "the authored value is read against the element again"
    );
    assert_eq!(
        state.style(panel).width,
        acacia_ui_style::LengthPercentageAuto::Px(15.0),
        "and the override is the value it was written as"
    );
}

/// An inherited longhand written at runtime reaches a descendant that declares
/// nothing of its own.
#[test]
fn an_inherited_override_reaches_a_descendant_that_declares_nothing() {
    let mut state =
        resolved(r#"<html><body><div id="panel"><span id="child"></span></div></body></html>"#);
    let panel = state.dom().query_selector("#panel").expect("panel");
    let child = state.dom().query_selector("#child").expect("child");
    let before = state.style(child).color;

    assert_eq!(
        state.live_node_mut(panel).unwrap().write_style(
            mounted_longhand("color"),
            &color_value([0.1, 0.2, 0.3, 1.0]),
            &[]
        ),
        Ok(true)
    );
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);

    let written = state.style(panel).color;
    assert_ne!(written, before);
    assert_eq!(
        state.style(child).color,
        written,
        "an inherited longhand reaches the subtree that inherits it"
    );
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
    world.insert_resource(UiDocumentStore::new());
    let entity = world.spawn();
    let mut state =
        resolved(r#"<html><body><div><div><span id="deep"></span></div></div></body></html>"#);
    let deep = state.dom().query_selector("#deep").expect("deep");
    assert_eq!(state.style(deep).opacity, 1.0);
    state.for_each_live_node_mut(|mut node| {
        node.clear_dirty(DirtyFlags::all());
    });
    state.css_handles.push(handle);
    world
        .resource_mut::<UiDocumentStore>()
        .insert(entity, state);

    ui_css_restyle_system(&mut world);

    let store = world.resource_mut::<UiDocumentStore>();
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
        r#"<html><head><style>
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
    use crate::{UiPopupAnchor, UiPopupBehavior};
    use acacia_ui_api::{UiLengthPercentage, UiPopupAlignment, UiPopupPlacement, UiPopupSide};

    let placement = UiPopupPlacement {
        side: UiPopupSide::Bottom,
        alignment: UiPopupAlignment::Start,
        offset: UiLengthPercentage::ZERO,
    };

    let mut state = resolved(
        r#"<html><head><style>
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
    state.open_popup(dlg, UiPopupAnchor::Point([0.0, 0.0]), placement, UiPopupBehavior::menu());
    state.open_popup(pop, UiPopupAnchor::Point([0.0, 0.0]), placement, UiPopupBehavior::menu());
    state.open_popup_owned(
        picker,
        UiPopupAnchor::Element(sel),
        placement,
        UiPopupBehavior::menu(),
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
    state.open_popup(dlg, UiPopupAnchor::Point([0.0, 0.0]), placement, UiPopupBehavior::modal());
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

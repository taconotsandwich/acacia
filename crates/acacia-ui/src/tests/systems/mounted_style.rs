// -----------------------------------------------------------------------
// Runtime style overrides in the cascade a mount resolves
// -----------------------------------------------------------------------

/// The identifier of one canonical longhand, by CSS name.
fn mounted_longhand(css_name: &str) -> acacia_ui_api::UiPropertyId {
    crate::longhand_id(css_name).expect("test names a canonical longhand")
}

/// Mount `markup` and resolve it once, so what follows is a change to a
/// document whose styles are already settled.
fn resolved(markup: &str) -> MountedUiInstance {
    let mut state = build_test_state(&crate::tests::document(markup), None);
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    state
}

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

    assert!(state.set_visible_at(panel, false));
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(panel).display, Display::None);

    assert!(state.set_visible_at(panel, true));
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
    assert!(!state.set_visible_at(hidden, true));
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
        state.write_style_at(panel, mounted_longhand("opacity"), &number_value(0.75), &[]),
        Ok(true)
    );
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(panel).opacity, 0.75);

    assert!(state.write_class_at(panel, "lit", true));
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
        state.write_style_at(panel, mounted_longhand("opacity"), &number_value(0.75), &[]),
        Ok(true)
    );
    resolve_styles_for_canvas(&mut state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(panel).opacity, 0.75);

    assert_eq!(
        state.clear_style_at(panel, mounted_longhand("opacity")),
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
        state.write_style_at(panel, mounted_longhand("opacity"), &number_value(0.75), &[]),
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
        state.write_style_at(panel, mounted_longhand("width"), &length_value(em), &[]),
        Err(crate::mounted::UiHandleRefusal::UnsupportedValue)
    );
    assert!(
        state.view().presentation(panel).is_empty(),
        "a refused write stores nothing"
    );

    // What the runtime can spell it writes, and the twin's authored `em` is
    // still read against the twin.
    assert_eq!(
        state.write_style_at(panel, mounted_longhand("width"), &px_value(15.0), &[]),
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
        state.write_style_at(twin, mounted_longhand("font-size"), &px_value(20.0), &[]),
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
        state.write_style_at(
            panel,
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
    assert_eq!(handle.state(), acacia_loader::HandleState::Loaded);

    let mut world = World::new();
    world.insert_resource(UiDocumentStore::new());
    let entity = world.spawn();
    let mut state =
        resolved(r#"<html><body><div><div><span id="deep"></span></div></div></body></html>"#);
    let deep = state.dom().query_selector("#deep").expect("deep");
    assert_eq!(state.style(deep).opacity, 1.0);
    for node in &mut state.nodes {
        node.dirty = DirtyFlags::empty();
    }
    state.css_handles.push(handle);
    world
        .resource_mut::<UiDocumentStore>()
        .insert(entity, state);

    ui_css_restyle_system(&mut world);

    let store = world.resource_mut::<UiDocumentStore>();
    let state = store.get_mut(entity).expect("mounted canvas");
    assert!(
        state.nodes[deep as usize]
            .dirty
            .contains(DirtyFlags::STYLE_DIRTY),
        "a sheet that matches anything must reach every node it could match"
    );
    resolve_styles_for_canvas(state, MediaEnvironment::default(), 0.0);
    assert_eq!(state.style(deep).opacity, 0.25);
}

/// Typing is a write to the mount. The document the canvas mounted is what a
/// second canvas would mount, and it still says what the author wrote.
#[test]
fn typing_into_an_input_writes_the_mount_and_not_the_document() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; }
</style></head><body><input id="f"></input></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 100);
    let input = node_index(&world, entity, "#f");
    let document = canvas(&world, entity).document.clone();
    let node_count = crate::tests::fixture_dom(&document).nodes.len();

    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    type_frame(&mut world, [20.0, 14.0], "typed");

    let state = canvas(&world, entity);
    assert_eq!(state.direct_text_content(input).as_deref(), Some("typed"));
    assert_eq!(
        crate::tests::fixture_dom(&document).direct_text_content(input),
        None,
        "the shared document is never typed into"
    );
    assert_eq!(
        crate::tests::fixture_dom(&document).nodes.len(),
        node_count,
        "and typing adds no node to it"
    );
    assert_eq!(
        state.selection().caret(),
        "typed".len(),
        "the caret is the mount's own"
    );
}

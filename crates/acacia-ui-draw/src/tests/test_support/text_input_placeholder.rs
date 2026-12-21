// A text input's placeholder is derived per frame from state the field already
// has -- its committed text children and its uncommitted IME composition -- and
// painted through the ordinary text path with a muted colour. These tests pin
// the states that derivation has to get right, and at every one of them that
// the hint never becomes document text, the control value, or a caret position.

pub const PLACEHOLDER_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; color: #ff0000; }
</style></head><body><input id="f" type="text" placeholder="NAME"></input></body></html>"#;

/// One frame of the engine's UI schedule, in its authored order: styles
/// resolve, layout shapes text (including a control's derived display text),
/// the atlas gains the glyphs, and paint emits them.
pub fn placeholder_frame(world: &mut World) {
    ui_style_resolution_system(world);
    ui_layout_system(world);
    ui_text_shaping_system(world);
    ui_paint_system(world);
}

/// Glyphs painted for `node` itself. A text input's display text is derived and
/// shaped under the control's own index, so for an `<input>` this is exactly
/// what the field showed: its preedit, its value, or its hint.
pub fn node_glyphs(world: &World, entity: acacia_core::Entity, node: Entity) -> Vec<UITextInstance> {
    canvas(world, entity)
        .geometry_cache
        .get(node)
        .map(|geo| geo.text.clone())
        .unwrap_or_default()
}

pub fn is_muted(glyph: &UITextInstance) -> bool {
    (glyph.color[3] - MUTED_ALPHA).abs() < 1e-4
}

pub fn derived_text(world: &World, entity: acacia_core::Entity, node: Entity) -> Option<String> {
    canvas(world, entity)
        .shaped_text_key(world, node)
        .map(|key| key.text.clone())
}

pub fn empty_input_paints_its_placeholder_without_entering_the_document() {
    let (mut world, entity) = input_canvas(PLACEHOLDER_DOC, 300, 100);
    let input = node_index(&world, entity, "#f");
    placeholder_frame(&mut world);

    {
        let state = canvas(&world, entity);
        assert_eq!(
            state.direct_text_content(&world, input),
            None,
            "the hint must not become the document's text"
        );
        let views = UIWorldViews::new(&world);
        assert_eq!(
            views.tree(&state).value(input, "value"),
            None,
            "the hint must not become the control's value"
        );
        assert_eq!(state.selection(&world).caret(), 0);
    }
    assert_eq!(derived_text(&world, entity, input).as_deref(), Some("NAME"));

    let glyphs = node_glyphs(&world, entity, input);
    assert!(
        !glyphs.is_empty(),
        "an empty, unfocused field paints its placeholder"
    );
    assert!(glyphs.iter().all(is_muted), "the hint paints muted");
    assert!(
        !world.resource::<UIDrawList>().text_instances.is_empty(),
        "the hint reaches the draw list, not just the geometry cache"
    );
}

/// Alpha a derived placeholder paints with in these fixtures: the field's own
/// opaque colour muted by the placeholder alpha multiplier.
pub(crate) const MUTED_ALPHA: f32 = 0.5;

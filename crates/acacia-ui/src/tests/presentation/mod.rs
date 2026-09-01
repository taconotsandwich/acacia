use acacia_core::AssetId;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_window::PRIMARY_WINDOW_ID;

use super::*;

fn state() -> UICanvasState {
    let loader = crate::UIDocumentLoader;
    let mut context = LoadContext::new(AssetId::new());
    let document = loader
        .load(
            br#"<html><body><div id="panel" data-acacia-id="panel"><span id="label">old</span><div data-action="play"><span id="child">go</span></div></div></body></html>"#,
            &mut context,
        )
        .unwrap();
    crate::systems::build_canvas_state_from_doc(
        &document,
        None,
        crate::systems::UICanvasBuildConfig {
            mode: crate::RenderMode::ScreenSpaceOverlay,
            scale_mode: crate::CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: crate::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
        },
    )
}

#[test]
fn presentation_updates_authored_state_without_structural_mutation() {
    let mut state = state();
    let node_count = state.dom.nodes.len();

    assert_eq!(
        set_presentation_text(&mut state, "label", "new"),
        Some(true)
    );
    assert_eq!(
        set_presentation_text(&mut state, "label", "new"),
        Some(false)
    );
    assert_eq!(
        set_presentation_style(&mut state, "panel", longhand("display"), "none"),
        Ok(true)
    );
    assert_eq!(
        set_presentation_class(&mut state, "panel", "active", true),
        Some(true)
    );

    let label = find_authored_node(&state.dom, "label").unwrap();
    let panel = find_authored_node(&state.dom, "panel").unwrap();
    assert_eq!(state.dom.direct_text_content(label).as_deref(), Some("new"),);
    assert_eq!(
        state.dom.nodes[panel as usize].attribute("style:display"),
        Some("none")
    );
    assert!(state.dom.nodes[panel as usize]
        .classes
        .iter()
        .any(|class| class == "active"));
    assert_eq!(state.dom.nodes.len(), node_count);
}

/// The identifier of one canonical longhand, by CSS name.
fn longhand(css_name: &str) -> UiPropertyId {
    acacia_ui_style::longhand_id(css_name).expect("test names a canonical longhand")
}

#[test]
fn runtime_style_writes_reach_any_canonical_longhand() {
    let mut state = state();
    // Nothing gates which longhand a script may write: the cascade re-parses
    // the value under the longhand's own name.
    assert_eq!(
        set_presentation_style(&mut state, "panel", longhand("border-top-width"), "2px"),
        Ok(true)
    );
    assert_eq!(
        set_presentation_style(&mut state, "panel", longhand("grid-column"), "1 / 3"),
        Ok(true)
    );
    let panel = find_authored_node(&state.dom, "panel").unwrap();
    assert_eq!(
        state.dom.nodes[panel as usize].attribute("style:border-top-width"),
        Some("2px")
    );
    assert_eq!(
        state.dom.nodes[panel as usize].attribute("style:grid-column"),
        Some("1 / 3")
    );
}

#[test]
fn a_shorthand_is_never_a_runtime_mutation_target() {
    // A shorthand is expanded before the cascade, so it carries no identifier
    // at all and a caller has nothing to name it with.
    for name in acacia_ui_style::shorthand_css_names() {
        assert_eq!(acacia_ui_style::longhand_id(name), None, "{name}");
    }

    // An identifier naming no longhand is refused, not written through.
    let mut state = state();
    assert_eq!(
        set_presentation_style(&mut state, "panel", UiPropertyId::ZERO, "4px"),
        Err(UiPresentationRefusal::NotALonghand)
    );
    assert_eq!(
        set_presentation_style(&mut state, "panel", UiPropertyId::new(u32::MAX), "4px"),
        Err(UiPresentationRefusal::NotALonghand)
    );
    assert!(
        state.dom.nodes.iter().all(|node| node
            .attributes
            .iter()
            .all(|(name, _)| !name.starts_with("style:"))),
        "a refused mutation must write nothing"
    );
}

/// Every canonical longhand is a runtime mutation target, and the value a
/// script writes is checked against that longhand's own grammar rather than
/// stored and quietly dropped by the cascade.
#[test]
fn the_writable_set_is_every_canonical_longhand_and_only_values_they_accept() {
    let mut state = state();
    let panel = find_authored_node(&state.dom, "panel").unwrap();
    for row in acacia_ui_style::longhands() {
        let name = row.name();
        assert_eq!(
            set_presentation_style(&mut state, "panel", row.id(), row.initial()),
            Ok(true),
            "`{name}` must accept its own initial value"
        );
        assert_eq!(
            set_presentation_style(&mut state, "panel", row.id(), "!"),
            Err(UiPresentationRefusal::UnsupportedValue),
            "`{name}` must refuse a value its grammar rejects"
        );
        assert_eq!(
            state.dom.nodes[panel as usize].attribute(&format!("style:{name}")),
            Some(row.initial()),
            "a refused value must not overwrite the stored one"
        );
    }
}

#[test]
fn an_unknown_element_is_refused_separately_from_an_unknown_property() {
    let mut state = state();
    assert_eq!(
        set_presentation_style(&mut state, "absent", longhand("display"), "none"),
        Err(UiPresentationRefusal::UnknownElement)
    );
}

#[test]
fn semantic_actions_resolve_from_descendants() {
    let state = state();
    let child = find_authored_node(&state.dom, "child").unwrap();
    assert_eq!(
        action_id_for_node(&state.dom, child),
        Some(UiActionId::from_name("play"))
    );
    assert_ne!(UiActionId::from_name("play"), UiActionId::from_name("load"));
    assert!(UiActionId::from_name("").is_zero());
}

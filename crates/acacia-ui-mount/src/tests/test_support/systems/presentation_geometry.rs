// -----------------------------------------------------------------------
// Presentation geometry: where an element is on its window, and what is
// under a point.
//
// Both answers are in logical window coordinates. A canvas is laid out in
// its own pixels and drawn somewhere on a window at some scale; the pointer
// path already maps a window position onto the canvas, and these read that
// mapping the other way. On a 2x window the display scale is the difference
// between a logical answer and a physical one, so these documents are the
// same ones the pointer tests use.
// -----------------------------------------------------------------------

/// Two 16px squares that do not overlap, laid out at known canvas positions:
/// `#near` covers `[0, 0]` to `[16, 16]` and `#far` covers `[16, 16]` to
/// `[32, 32]`.
pub const GEOMETRY_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#near { position: absolute; left: 0; top: 0; width: 16px; height: 16px; }
#far { position: absolute; left: 16px; top: 16px; width: 16px; height: 16px; }
</style></head><body><div id="near"></div><div id="far"></div></body></html>"#;

/// The rectangle one authored id occupies on its window.
pub fn element_rect(
    world: &World,
    entity: acacia_core::Entity,
    authored_id: &str,
) -> Result<acacia_ui_api::UIElementRect, acacia_ui_api::UICommandError> {
    let state = canvas(world, entity);
    let element = state
        .element_handle(world, authored_id)
        .expect("test document authors this id");
    crate::presentation_element_rect(world, &state, element)
}

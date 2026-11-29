use super::*;

pub fn lit_renderer() -> (ViewportRenderer, Entity) {
    let mut r = ViewportRenderer::new(64, 64);
    let light = r.app.world.spawn();
    r.app.world.add_component(light, at(Vec3::ZERO));
    r.app.world.add_component(light, PointLight3D::default());
    r.entity_to_node.insert(light, "light".to_string());
    (r, light)
}

pub fn painted(
    r: &mut ViewportRenderer,
) -> acacia_editor_host::viewport_contract::AuthoringOverlay {
    r.authoring_overlay()
        .expect("a light guide should draw an authoring overlay")
}

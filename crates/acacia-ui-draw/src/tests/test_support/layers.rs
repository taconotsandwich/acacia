/// Paint `html`, with `promoted` naming the elements the compositor is
/// carrying an opacity for -- which is what asks for a layer today.
pub fn layered_canvas(html: &str, promoted: &[(&str, f32)]) -> (World, acacia_core::Entity) {
    let (mut world, entity) = input_canvas(html, 200, 300);
    let carried: Vec<(Entity, f32)> = promoted
        .iter()
        .map(|(selector, value)| (node_index(&world, entity, selector), *value))
        .collect();
    for (node, value) in carried {
        if let Some(mut style) = world.get_component_mut::<acacia_ui_mount::UIComputedStyle>(node) {
            style.set_compositor_opacity(Some(value));
        }
    }
    ui_paint_system(&mut world);
    (world, entity)
}

pub(crate) fn assert_layer_rect(actual: Option<[f32; 4]>, expected: [f32; 4]) {
    let actual = actual.expect("the layer drew something");
    assert!(
        actual
            .iter()
            .zip(expected.iter())
            .all(|(a, b)| (a - b).abs() < 1.0e-3),
        "expected {expected:?}, got {actual:?}"
    );
}

/// Paint `html`, with `promoted` naming the elements the compositor is
/// carrying an opacity for -- which is what asks for a layer today.
pub fn layered_canvas(html: &str, promoted: &[(&str, f32)]) -> (World, acacia_core::Entity) {
    let (mut world, entity) = input_canvas(html, 200, 300);
    let carried: Vec<(u32, f32)> = promoted
        .iter()
        .map(|(selector, value)| (node_index(&world, entity, selector), *value))
        .collect();
    {
        let store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(entity).expect("a mounted canvas");
        for (node, value) in carried {
            state.compositor_opacity.insert(node, value);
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

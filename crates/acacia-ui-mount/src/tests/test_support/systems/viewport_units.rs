// -----------------------------------------------------------------------
// Viewport invalidation: a viewport dimension that changed restyles what
// measured itself against that axis
// -----------------------------------------------------------------------

/// A document whose elements each measure themselves against one axis of the
/// viewport, one axis of it whichever that turns out to be, or nothing.
pub fn viewport_document() -> crate::CompiledUIDocument {
    crate::test_support::document(
        r#"
            <html>
              <head><style>
                #wide { width: 50vw; }
                #tall { height: 50vh; }
                #shorter { width: 10vmin; }
                #fixed { width: 1px; }
              </style></head>
              <body>
                <div id="wide"></div>
                <div id="tall"></div>
                <div id="shorter"></div>
                <div id="fixed"></div>
              </body>
            </html>
        "#,
    )
}

/// A surface of the given size, with nothing else to say about itself.
pub fn surface(width: f32, height: f32) -> MediaEnvironment {
    MediaEnvironment {
        viewport: Viewport { width, height },
        ..Default::default()
    }
}

/// Forget every mark the last pass left and write a width no declaration in
/// the document says, so a value that survives the next pass proves the
/// element was not restyled.
pub fn poison(world: &mut World, state: &mut MountedUIInstance, nodes: &[acacia_core::Entity]) {
    let all = {
        let views = crate::ecs_dom::UIWorldViews::new(world);
        views.tree(state).pre_order().collect::<Vec<_>>()
    };
    for entity in all {
        state.clear_dirty(world, entity, DirtyFlags::all());
    }
    for &node in nodes {
        world
            .get_component_mut::<crate::components::UIComputedStyle>(node)
            .unwrap()
            .computed
            .width = acacia_ui_style::LengthPercentageAuto::Px(42.0);
    }
}

pub fn width_of(
    world: &World,
    state: &MountedUIInstance,
    node: acacia_core::Entity,
) -> acacia_ui_style::LengthPercentageAuto {
    state.style(world, node).width
}

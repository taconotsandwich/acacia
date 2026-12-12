// -----------------------------------------------------------------------
// Viewport invalidation: a viewport dimension that changed restyles what
// measured itself against that axis
// -----------------------------------------------------------------------

/// A document whose elements each measure themselves against one axis of the
/// viewport, one axis of it whichever that turns out to be, or nothing.
pub fn viewport_document() -> crate::CompiledUiDocument {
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
pub fn poison(state: &mut MountedUiInstance, nodes: &[u32]) {
    state.for_each_live_node_mut(|mut node| {
        node.clear_dirty(DirtyFlags::all());
    });
    for &node in nodes {
        state.live_node_mut(node).unwrap().state_mut().computed_style.width =
            acacia_ui_style::LengthPercentageAuto::Px(42.0);
    }
}

pub fn width_of(state: &MountedUiInstance, node: u32) -> acacia_ui_style::LengthPercentageAuto {
    state.style(node).width
}

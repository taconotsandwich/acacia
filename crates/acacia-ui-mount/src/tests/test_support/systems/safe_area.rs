// -----------------------------------------------------------------------
// Safe-area environment values: what the platform draws over the window a
// canvas is on reaches that canvas's declarations, and a window that reports
// different insets restyles only what read them.
// -----------------------------------------------------------------------

/// A document whose elements each read a different edge, or none.
pub fn inset_document() -> crate::CompiledUIDocument {
    crate::test_support::document(
        r#"
            <html>
              <head><style>
                #top { width: env(safe-area-inset-top); }
                #left { width: env(safe-area-inset-left); }
                #fallback { width: env(titlebar-area-height, 7px); }
                #fixed { width: 1px; }
              </style></head>
              <body>
                <div id="top"></div>
                <div id="left"></div>
                <div id="fallback"></div>
                <div id="fixed"></div>
              </body>
            </html>
        "#,
    )
}

/// A 800 by 600 surface with a notch `top` deep and a side bar `left` wide.
pub fn covered_surface(top: f32, left: f32) -> MediaEnvironment {
    MediaEnvironment {
        safe_area: acacia_ui_style::SafeArea {
            top,
            left,
            ..acacia_ui_style::SafeArea::ZERO
        },
        ..surface(800.0, 600.0)
    }
}

/// A window `width` by `height` physical pixels, drawn at `scale_factor`, with
/// a notch `top` physical pixels deep.
pub fn notched_window(width: u32, height: u32, scale_factor: f64, top: f32) -> WindowState {
    WindowState {
        width,
        height,
        scale_factor,
        safe_area: acacia_window::WindowSafeArea {
            top,
            ..acacia_window::WindowSafeArea::NONE
        },
        ..WindowState::default()
    }
}

/// A canvas built from `doc` and drawn on `window`.
pub fn canvas_on_window(
    world: &mut World,
    canvas: acacia_core::Entity,
    doc: &crate::CompiledUIDocument,
    window: acacia_window::WindowId,
) -> MountedUIInstance {
    let mut state = build_test_state_on(world, canvas, doc, None);
    state.target_window = window;
    state
}

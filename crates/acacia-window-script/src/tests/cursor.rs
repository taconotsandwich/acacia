use acacia_script_host::test_harness::ScriptHarness;
use acacia_window::{PointerCapabilities, WindowCommands, WindowState, Windows};

use super::*;

fn hides_and_draws_shapes() -> PointerCapabilities {
    PointerCapabilities {
        visibility: true,
        icons: true,
        ..PointerCapabilities::default()
    }
}

/// A game with a main window and no input system.
fn harness_with(capabilities: PointerCapabilities) -> (ScriptHarness, acacia_ecs::Entity) {
    let mut harness = ScriptHarness::new();
    let state = WindowState::default();
    harness.insert_resource(Windows::from_primary(state.clone()));
    harness.insert_resource(state);
    harness.insert_resource(WindowCommands::default());
    harness.insert_resource(capabilities);
    let node = harness.spawn();
    (harness, node)
}

fn queued(ctx: &ScriptCtx<'_>) -> Vec<WindowCommand> {
    ctx.resource::<WindowCommands>().unwrap().queue.clone()
}

fn set_icon(icon: CursorIcon) -> WindowCommand {
    WindowCommand::SetCursorIcon {
        id: WindowId::PRIMARY,
        icon,
    }
}

/// Apply the queued commands to the main window's pointer, as the platform
/// does after the frame: to the window's own state and to its copy in the
/// window list. Leaves the queue empty.
fn platform_applies(ctx: &mut ScriptCtx<'_>) {
    let commands = std::mem::take(&mut ctx.resource_mut::<WindowCommands>().unwrap().queue);
    let state = {
        let mut state = ctx.resource_mut::<WindowState>().unwrap();
        for command in &commands {
            state.record_pointer_command(command);
        }
        state.clone()
    };
    ctx.resource_mut::<Windows>().unwrap().sync_primary_state(&state);
}

/// With no input system to weigh the shape against, every shape goes to the
/// main window, the default one too: it is how the pointer is given back.
#[test]
fn without_an_input_system_the_main_window_takes_every_shape() {
    let (mut harness, node) = harness_with(hides_and_draws_shapes());
    harness.ctx(node, |ctx| {
        for &icon in CursorIcon::ALL {
            assert_eq!(Cursor::set_icon(ctx, icon), Ok(()), "{icon:?}");
        }
        let asked: Vec<_> = CursorIcon::ALL.iter().copied().map(set_icon).collect();
        assert_eq!(queued(ctx), asked);
    });
}

/// The visibility a window reads counts its pointer's shape: `Hidden` reads
/// as not visible, also to a script that asks the window to show the
/// pointer, until another shape takes its place.
#[test]
fn the_hidden_shape_is_the_visibility_the_window_reads() {
    let (mut harness, node) = harness_with(hides_and_draws_shapes());
    harness.ctx(node, |ctx| {
        assert_eq!(Window::main().cursor_visible(ctx), Some(true));

        assert_eq!(Cursor::set_icon(ctx, CursorIcon::Hidden), Ok(()));
        assert_eq!(
            Window::main().cursor_visible(ctx),
            Some(true),
            "the pointer hides once the platform applies the shape"
        );
        platform_applies(ctx);
        assert_eq!(Window::main().cursor_visible(ctx), Some(false));

        assert_eq!(Window::main().set_cursor_visible(ctx, true), Ok(()));
        platform_applies(ctx);
        assert_eq!(Window::main().cursor_visible(ctx), Some(false));

        assert_eq!(Cursor::set_icon(ctx, CursorIcon::Crosshair), Ok(()));
        platform_applies(ctx);
        assert_eq!(Window::main().cursor_visible(ctx), Some(true));
    });
}

/// A pointer is asked only for what its platform does: the default shape
/// always, hiding where the platform hides a pointer, any other shape where
/// it draws shapes. A refused shape asks nothing of the window.
#[test]
fn a_shape_the_pointer_cannot_take_is_refused() {
    let unsupported = |result: Result<(), WindowError>| matches!(result, Err(WindowError::UnsupportedPointer(_)));

    let (mut harness, node) = harness_with(PointerCapabilities::default());
    harness.ctx(node, |ctx| {
        assert!(unsupported(Cursor::set_icon(ctx, CursorIcon::Pointer)));
        assert!(unsupported(Cursor::set_icon(ctx, CursorIcon::Hidden)));
        assert!(queued(ctx).is_empty());
        assert_eq!(Cursor::set_icon(ctx, CursorIcon::Default), Ok(()));
        assert_eq!(queued(ctx), vec![set_icon(CursorIcon::Default)]);
    });

    let draws_shapes = PointerCapabilities {
        icons: true,
        ..PointerCapabilities::default()
    };
    let (mut harness, node) = harness_with(draws_shapes);
    harness.ctx(node, |ctx| {
        assert_eq!(
            Cursor::set_icon(ctx, CursorIcon::Hidden),
            Err(WindowError::UnsupportedPointer(
                "pointer operation Visibility(false) is not supported by this window backend".to_owned()
            ))
        );
        assert_eq!(Cursor::set_icon(ctx, CursorIcon::Text), Ok(()));
        assert_eq!(queued(ctx), vec![set_icon(CursorIcon::Text)]);
    });
}

/// A world with neither an input system nor windows has no pointer to
/// shape, and says which resource it lacks.
#[test]
fn a_world_without_windows_refuses_the_shape() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.ctx(node, |ctx| {
        assert_eq!(
            Cursor::set_icon(ctx, CursorIcon::Pointer),
            Err(WindowError::MissingResource("Windows"))
        );
    });
}

#[cfg(feature = "input")]
mod input {
    use acacia_input::engine::InputState;
    use acacia_input::ui_bridge::UIWindowContextClaim;
    use acacia_input::{CursorState, Input};

    use super::*;

    /// A game with a main window and the input system.
    fn harness_with_input(capabilities: PointerCapabilities) -> (ScriptHarness, acacia_ecs::Entity) {
        let (mut harness, node) = harness_with(capabilities);
        harness.insert_resource(acacia_input::engine::input_new());
        (harness, node)
    }

    /// The shape the input system gives the main window once it weighs the
    /// requests for its pointer.
    fn weighed(ctx: &mut ScriptCtx<'_>) -> CursorIcon {
        let mut cursor = CursorState::new();
        let mut input = ctx.resource_mut::<Input>().unwrap();
        InputState::of_mut(&mut input).resolve_window_cursors(&mut cursor, false);
        cursor
            .window_appearance(WindowId::PRIMARY.value())
            .map(|state| state.icon)
            .expect("the main window has a cursor")
    }

    /// The UI's claim on the main window's pointer: `icon` while an element
    /// under the pointer asks for one, none once the pointer leaves it.
    fn ui_claims(ctx: &mut ScriptCtx<'_>, icon: Option<CursorIcon>) {
        let mut input = ctx.resource_mut::<Input>().unwrap();
        InputState::of_mut(&mut input).apply_ui_context_claims(&[UIWindowContextClaim {
            window: WindowId::PRIMARY.value(),
            owns_pointer: icon.is_some(),
            cursor_request: icon.map(acacia_input::cursor::CursorRequest::Icon),
            ..Default::default()
        }]);
    }

    /// The shape goes to the input system as the script's request, never
    /// straight to the window, so the UI's request outranks it and it shows
    /// again after the UI lets the pointer go.
    #[test]
    fn with_an_input_system_the_shape_is_weighed_with_the_ui() {
        let (mut harness, node) = harness_with_input(hides_and_draws_shapes());
        harness.ctx(node, |ctx| {
            for &icon in CursorIcon::ALL {
                assert_eq!(Cursor::set_icon(ctx, icon), Ok(()), "{icon:?}");
                assert_eq!(weighed(ctx), icon);
            }
            assert!(queued(ctx).is_empty(), "the window is asked by the input system");

            assert_eq!(Cursor::set_icon(ctx, CursorIcon::Crosshair), Ok(()));
            ui_claims(ctx, Some(CursorIcon::Pointer));
            assert_eq!(weighed(ctx), CursorIcon::Pointer);
            ui_claims(ctx, None);
            assert_eq!(weighed(ctx), CursorIcon::Crosshair);
        });
    }

    /// The default shape withdraws the script's request, so the pointer is
    /// whatever the window's other requests make it.
    #[test]
    fn the_default_shape_gives_the_pointer_back() {
        let (mut harness, node) = harness_with_input(hides_and_draws_shapes());
        harness.ctx(node, |ctx| {
            assert_eq!(Cursor::set_icon(ctx, CursorIcon::Wait), Ok(()));
            assert_eq!(Cursor::set_icon(ctx, CursorIcon::Default), Ok(()));
            assert_eq!(weighed(ctx), CursorIcon::Default);
            assert!(queued(ctx).is_empty());
        });
    }

    /// A refused shape leaves the request the script made before it.
    #[test]
    fn a_refused_shape_leaves_the_request_before_it() {
        let draws_shapes = PointerCapabilities {
            icons: true,
            ..PointerCapabilities::default()
        };
        let (mut harness, node) = harness_with_input(draws_shapes);
        harness.ctx(node, |ctx| {
            assert_eq!(Cursor::set_icon(ctx, CursorIcon::Move), Ok(()));
            assert_eq!(
                Cursor::set_icon(ctx, CursorIcon::Hidden),
                Err(WindowError::UnsupportedPointer(
                    "pointer operation Visibility(false) is not supported by this window backend".to_owned()
                ))
            );
            assert_eq!(weighed(ctx), CursorIcon::Move);
        });
    }

    /// The input system needs no window resources to take the request: the
    /// window is asked later, by the input system.
    #[test]
    fn the_request_needs_only_the_input_system() {
        let mut harness = ScriptHarness::new();
        harness.insert_resource(acacia_input::engine::input_new());
        harness.insert_resource(hides_and_draws_shapes());
        let node = harness.spawn();
        harness.ctx(node, |ctx| {
            assert_eq!(Cursor::set_icon(ctx, CursorIcon::Help), Ok(()));
            assert_eq!(weighed(ctx), CursorIcon::Help);
        });
    }

    #[test]
    fn set_cursor_records_asset_and_runtime_pictures_and_nil_clears() {
        use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
        use acacia_core::{AssetId, TextureRef, Vector2};
        use acacia_input::cursor::PendingCursorPicture;
        use acacia_window::CursorMode;

        let caps = PointerCapabilities {
            icons: true,
            custom_images: true,
            ..PointerCapabilities::default()
        };
        let (mut harness, node) = harness_with_input(caps);
        let mut cursor_state = CursorState::new();
        cursor_state.enable_picture_resolver();
        harness.insert_resource(cursor_state);
        let asset = texture_ref_from_parts(TextureRefParts::Texture(AssetId::new()));
        let runtime = texture_ref_from_parts(TextureRefParts::RuntimeTexture(42));

        harness.ctx(node, |ctx| {
            assert_eq!(
                Cursor::set_cursor(ctx, asset, Vector2::new(4.0, 5.0), CursorMode::Auto),
                Ok(())
            );
            {
                let cursor = ctx.resource::<CursorState>().unwrap();
                assert_eq!(cursor.texture, asset);
                assert_eq!(
                    cursor.pending_picture(),
                    Some(PendingCursorPicture {
                        window: WindowId::PRIMARY.value(),
                        texture: asset,
                        hotspot: [4.0, 5.0],
                    })
                );
            }

            assert_eq!(
                Cursor::set_cursor(ctx, runtime, Vector2::new(1.0, 2.0), CursorMode::Auto),
                Ok(())
            );
            {
                let cursor = ctx.resource::<CursorState>().unwrap();
                assert_eq!(cursor.texture, runtime);
                assert_eq!(
                    cursor.pending_picture(),
                    Some(PendingCursorPicture {
                        window: WindowId::PRIMARY.value(),
                        texture: runtime,
                        hotspot: [1.0, 2.0],
                    })
                );
            }

            assert_eq!(Cursor::set_icon(ctx, CursorIcon::Crosshair), Ok(()));
            {
                let cursor = ctx.resource::<CursorState>().unwrap();
                assert!(cursor.texture.is_nil());
                assert!(!cursor.is_picture_pending());
            }
            assert_eq!(weighed(ctx), CursorIcon::Crosshair);

            assert_eq!(
                Cursor::set_cursor(ctx, TextureRef::nil(), Vector2::ZERO, CursorMode::Auto),
                Ok(())
            );
            {
                let cursor = ctx.resource::<CursorState>().unwrap();
                assert!(cursor.texture.is_nil());
                assert!(!cursor.is_picture_pending());
            }
            assert_eq!(weighed(ctx), CursorIcon::Default);
        });
    }

    #[test]
    fn set_cursor_refuses_bad_values_unsupported_pointer_and_missing_state() {
        use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
        use acacia_core::{AssetId, TextureKind, TextureRef, Vector2};
        use acacia_window::CursorMode;

        let caps = PointerCapabilities {
            custom_images: true,
            ..PointerCapabilities::default()
        };
        let (mut harness, node) = harness_with_input(caps);
        let mut cursor_state = CursorState::new();
        cursor_state.enable_picture_resolver();
        harness.insert_resource(cursor_state);
        let asset = texture_ref_from_parts(TextureRefParts::Texture(AssetId::new()));
        let runtime = texture_ref_from_parts(TextureRefParts::RuntimeTexture(7));
        let render = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(7));
        let render_asset = texture_ref_from_parts(TextureRefParts::RenderTexture(AssetId::new()));

        harness.ctx(node, |ctx| {
            assert_eq!(
                Cursor::set_cursor(ctx, asset, Vector2::new(f32::NAN, 0.0), CursorMode::Auto),
                Err(WindowError::NonFiniteHotspot)
            );
            assert_eq!(
                Cursor::set_cursor(ctx, asset, Vector2::new(0.0, f32::NEG_INFINITY), CursorMode::Auto),
                Err(WindowError::NonFiniteHotspot)
            );
            assert_eq!(
                Cursor::set_cursor(ctx, asset, Vector2::ZERO, CursorMode::ForceSoftware),
                Err(WindowError::UnsupportedSoftwareCursor)
            );
            assert_eq!(
                Cursor::set_cursor(ctx, render, Vector2::ZERO, CursorMode::Auto),
                Err(WindowError::NoCpuPixels(TextureKind::RuntimeRenderTexture))
            );
            assert_eq!(
                Cursor::set_cursor(ctx, render_asset, Vector2::ZERO, CursorMode::Auto),
                Err(WindowError::NoCpuPixels(TextureKind::RenderTexture))
            );
            assert!(ctx.resource::<CursorState>().unwrap().texture.is_nil());
        });

        let (mut no_rendering, no_rendering_node) = harness_with_input(caps);
        no_rendering.insert_resource(CursorState::new());
        no_rendering.ctx(no_rendering_node, |ctx| {
            assert_eq!(
                Cursor::set_cursor(ctx, asset, Vector2::ZERO, CursorMode::Auto),
                Err(WindowError::RenderingUnavailable)
            );
            assert_eq!(
                Cursor::set_cursor(ctx, runtime, Vector2::ZERO, CursorMode::Auto),
                Err(WindowError::RenderingUnavailable)
            );
            assert_eq!(
                Cursor::set_cursor(ctx, TextureRef::nil(), Vector2::ZERO, CursorMode::Auto),
                Ok(())
            );
        });

        let (mut no_images, no_images_node) = harness_with_input(PointerCapabilities::default());
        let mut no_images_cursor = CursorState::new();
        no_images_cursor.enable_picture_resolver();
        no_images.insert_resource(no_images_cursor);
        no_images.ctx(no_images_node, |ctx| {
            assert_eq!(
                Cursor::set_cursor(ctx, asset, Vector2::ZERO, CursorMode::Auto),
                Err(WindowError::UnsupportedPointer(
                    "this window backend does not support custom cursor images".to_string()
                ))
            );
            assert_eq!(
                Cursor::set_cursor(ctx, runtime, Vector2::ZERO, CursorMode::Auto),
                Err(WindowError::UnsupportedPointer(
                    "this window backend does not support custom cursor images".to_string()
                ))
            );
            assert_eq!(
                Cursor::set_cursor(ctx, TextureRef::nil(), Vector2::ZERO, CursorMode::Auto),
                Ok(())
            );
        });

        let (mut no_state, no_state_node) = harness_with_input(caps);
        no_state.ctx(no_state_node, |ctx| {
            assert_eq!(
                Cursor::set_cursor(ctx, asset, Vector2::ZERO, CursorMode::Auto),
                Err(WindowError::MissingResource("CursorState"))
            );
        });
    }
}

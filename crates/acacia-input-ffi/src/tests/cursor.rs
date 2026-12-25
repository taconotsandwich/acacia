use super::*;
use acacia_ecs::World;
use acacia_scripting_core::ffi::world_ptr::enter_world;

#[test]
fn unsupported_custom_cursor_does_not_create_pending_state() {
    let mut world = World::new();
    world.insert_resource(PointerCapabilities::default());
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_cursor_set_custom(42, 0.0, 0.0, 0), StatusCode::Unsupported);
        scope.with_mut(|world| assert!(world.get_resource::<acacia_input::CursorState>().is_none()));
        assert_eq!(acacia_cursor_set_custom(0, 0.0, 0.0, 0), StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn malformed_custom_cursor_requests_are_invalid() {
    assert_eq!(acacia_cursor_set_custom(0, 0.0, 0.0, 2), StatusCode::InvalidArgument);
    assert_eq!(
        acacia_cursor_set_custom(0, f32::NAN, 0.0, 0),
        StatusCode::InvalidArgument
    );
}

/// The engine draws no cursor of its own, so a script that insists on one is
/// told so rather than shown the platform's.
#[test]
fn a_software_cursor_is_unsupported() {
    let mut world = World::new();
    world.insert_resource(PointerCapabilities {
        custom_images: true,
        ..PointerCapabilities::default()
    });
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_cursor_set_custom(0, 0.0, 0.0, FORCE_SOFTWARE),
            StatusCode::Unsupported
        );
        scope.with_mut(|world| assert!(world.get_resource::<acacia_input::CursorState>().is_none()));
    })
    .expect("no world is bound");
}

#[cfg(feature = "window")]
mod window {
    use super::*;
    use acacia_gpu::TextureFormat;
    use acacia_gpu::runtime_texture::{RuntimeTextureEntry, RuntimeTextureRegistry};
    use acacia_rhi::Handle;
    use acacia_scripting_core::error_buffer::peek_last_error;
    use acacia_window::{CursorIcon, PRIMARY_WINDOW_ID, WindowCommand, WindowCommands, WindowCursorImage};

    /// A world whose window draws pictures, holding one texture of the
    /// given size and format with every byte numbered.
    fn world_with_texture(width: u32, height: u32, format: TextureFormat) -> (World, Handle<RuntimeTextureEntry>) {
        let mut world = World::new();
        world.insert_resource(PointerCapabilities {
            custom_images: true,
            ..PointerCapabilities::default()
        });
        let mut registry = RuntimeTextureRegistry::new();
        let handle = registry
            .create(width, height, format, &acacia_rhi::GraphicsLimits::default())
            .expect("a texture with an area");
        let texture = registry.get_mut(handle).expect("just created");
        for (index, byte) in acacia_gpu::engine::RuntimeTextureState::of_mut(texture)
            .cpu_buffer
            .iter_mut()
            .enumerate()
        {
            *byte = index as u8;
        }
        world.insert_resource(registry);
        world.insert_resource(WindowCommands::default());
        (world, handle)
    }

    fn queued(world: &mut World) -> Vec<WindowCommand> {
        acacia_window::sync_input_cursor_commands(world);
        world
            .get_resource::<WindowCommands>()
            .map(|commands| commands.queue.clone())
            .unwrap_or_default()
    }

    #[test]
    fn a_texture_becomes_the_primary_windows_pointer() {
        let (mut world, handle) = world_with_texture(4, 2, TextureFormat::Rgba8Unorm);
        enter_world(&mut world, |_| {
            assert_eq!(acacia_cursor_set_custom(handle.value(), 1.0, 9.0, 0), StatusCode::Ok);
        })
        .expect("no world is bound");
        let pixels: Vec<u8> = (0..4 * 2 * 4).map(|index| index as u8).collect();
        assert_eq!(
            queued(&mut world),
            vec![WindowCommand::SetCursorImage {
                id: PRIMARY_WINDOW_ID,
                image: WindowCursorImage::new(pixels.into(), 4, 2, [1, 1]).unwrap(),
            }],
            "the pixels as they are, with the hotspot kept on the picture"
        );
        let cursor = world.resource::<acacia_input::CursorState>();
        assert_eq!(cursor.texture_handle, handle.value());
    }

    #[test]
    fn no_texture_puts_the_platform_cursor_back() {
        let (mut world, _) = world_with_texture(1, 1, TextureFormat::Rgba8Unorm);
        enter_world(&mut world, |_| {
            assert_eq!(acacia_cursor_set_custom(0, 0.0, 0.0, 0), StatusCode::Ok);
        })
        .expect("no world is bound");
        assert_eq!(
            queued(&mut world),
            vec![WindowCommand::SetCursorIcon {
                id: PRIMARY_WINDOW_ID,
                icon: CursorIcon::Default,
            }]
        );
    }

    #[test]
    fn zero_handle_resets_while_unregistered_nonzero_handle_is_invalid() {
        let mut world = World::new();
        world.insert_resource(PointerCapabilities {
            custom_images: true,
            ..PointerCapabilities::default()
        });
        world.insert_resource(WindowCommands::default());
        enter_world(&mut world, |_| {
            assert_eq!(acacia_cursor_set_custom(0, 0.0, 0.0, 0), StatusCode::Ok);
            assert_eq!(acacia_cursor_set_custom(1, 0.0, 0.0, 0), StatusCode::InvalidArgument);
        })
        .expect("no world is bound");
        assert_eq!(
            queued(&mut world),
            vec![WindowCommand::SetCursorIcon {
                id: PRIMARY_WINDOW_ID,
                icon: CursorIcon::Default,
            }]
        );
    }

    /// A texture the window could not show is refused where the script asked,
    /// and leaves both the window and the cursor state as they were.
    #[test]
    fn a_texture_no_window_could_show_is_refused() {
        for (width, height, format, why) in [
            (2, 2, TextureFormat::R8Unorm, "RGBA8"),
            (2, 2, TextureFormat::Rgba16Float, "RGBA8"),
            (257, 1, TextureFormat::Rgba8Unorm, "256x256"),
            (1, 257, TextureFormat::Rgba8UnormSrgb, "256x256"),
        ] {
            let (mut world, handle) = world_with_texture(width, height, format);
            enter_world(&mut world, |scope| {
                assert_eq!(
                    acacia_cursor_set_custom(handle.value(), 0.0, 0.0, 0),
                    StatusCode::InvalidArgument,
                    "{width}x{height} {format:?}"
                );
                assert!(
                    peek_last_error().contains(why),
                    "{width}x{height} {format:?}: {}",
                    peek_last_error()
                );
                scope.with_mut(|world| {
                    assert!(world.get_resource::<acacia_input::CursorState>().is_none());
                });
            })
            .expect("no world is bound");
            assert!(queued(&mut world).is_empty(), "{width}x{height} {format:?}");
        }
    }

    #[test]
    fn a_handle_that_names_no_texture_is_refused() {
        let (mut world, handle) = world_with_texture(1, 1, TextureFormat::Rgba8Unorm);
        world.resource_mut::<RuntimeTextureRegistry>().destroy(handle);
        enter_world(&mut world, |_| {
            assert_eq!(
                acacia_cursor_set_custom(handle.value(), 0.0, 0.0, 0),
                StatusCode::InvalidArgument
            );
        })
        .expect("no world is bound");
        assert!(queued(&mut world).is_empty());
    }

    /// The largest picture a script may set is still a picture.
    #[test]
    fn a_srgb_texture_at_the_size_limit_is_shown() {
        let (mut world, handle) = world_with_texture(256, 256, TextureFormat::Rgba8UnormSrgb);
        enter_world(&mut world, |_| {
            assert_eq!(acacia_cursor_set_custom(handle.value(), 0.0, 0.0, 0), StatusCode::Ok);
        })
        .expect("no world is bound");
        assert!(matches!(
            queued(&mut world).as_slice(),
            [WindowCommand::SetCursorImage { image, .. }] if image.width == 256 && image.height == 256
        ));
    }
}

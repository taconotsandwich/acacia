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

/// A world whose pointer hides and draws shapes.
fn world_with_a_pointer_that_takes_every_shape() -> World {
    let mut world = World::new();
    world.insert_resource(PointerCapabilities {
        visibility: true,
        icons: true,
        ..PointerCapabilities::default()
    });
    world
}

/// Weigh the cursor requests on the world's `Input`, as the input poll does
/// each frame, into a cursor state of their own.
fn weighed(world: &mut World) -> acacia_input::CursorState {
    let mut cursor = acacia_input::CursorState::new();
    acacia_input::engine::InputState::of_mut(&mut world.resource_mut::<acacia_input::Input>())
        .resolve_window_cursors(&mut cursor, false);
    cursor
}

/// The shape the weighed requests give the primary window.
fn weighed_icon(world: &mut World) -> CursorIcon {
    weighed(world)
        .window_appearance(primary_window())
        .map(|state| state.icon)
        .expect("the primary window has a cursor")
}

#[test]
fn every_shape_crosses_the_c_abi_as_its_own_number() {
    let mut world = world_with_a_pointer_that_takes_every_shape();
    for &icon in CursorIcon::ALL {
        enter_world(&mut world, |_| {
            assert_eq!(acacia_cursor_set_icon(icon as u8), StatusCode::Ok, "{icon:?}");
        })
        .expect("no world is bound");
        assert_eq!(weighed_icon(&mut world), icon);
    }
}

#[test]
fn a_number_no_shape_has_is_invalid() {
    let mut world = world_with_a_pointer_that_takes_every_shape();
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_cursor_set_icon(CursorIcon::ALL.len() as u8),
            StatusCode::InvalidArgument,
            "the first number past the last shape"
        );
        assert_eq!(acacia_cursor_set_icon(u8::MAX), StatusCode::InvalidArgument);
        scope.with_mut(|world| assert!(world.get_resource::<acacia_input::Input>().is_none()));
    })
    .expect("no world is bound");
}

#[test]
fn a_shape_without_a_world_is_an_internal_error() {
    assert_eq!(
        acacia_cursor_set_icon(CursorIcon::Pointer as u8),
        StatusCode::InternalError
    );
}

/// A shape the platform's pointer cannot take is refused where the script
/// asked, names what the platform lacks, and leaves the request before it.
#[test]
fn a_shape_the_pointer_cannot_take_is_unsupported() {
    use acacia_scripting_core::error_buffer::peek_last_error;

    let mut world = World::new();
    world.insert_resource(PointerCapabilities {
        icons: true,
        ..PointerCapabilities::default()
    });
    enter_world(&mut world, |_| {
        assert_eq!(acacia_cursor_set_icon(CursorIcon::Text as u8), StatusCode::Ok);
        assert_eq!(
            acacia_cursor_set_icon(CursorIcon::Hidden as u8),
            StatusCode::Unsupported
        );
        assert!(peek_last_error().contains("Visibility(false)"), "{}", peek_last_error());
    })
    .expect("no world is bound");
    assert_eq!(weighed_icon(&mut world), CursorIcon::Text);
}

/// A pointer that draws no shapes still takes the default one, which is the
/// one it shows unasked, and a refused shape makes no input state.
#[test]
fn a_pointer_without_shapes_takes_only_the_default() {
    use acacia_scripting_core::error_buffer::peek_last_error;

    let mut world = World::new();
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_cursor_set_icon(CursorIcon::Pointer as u8),
            StatusCode::Unsupported
        );
        assert!(
            peek_last_error().contains("Icon { default: false }"),
            "{}",
            peek_last_error()
        );
        scope.with_mut(|world| assert!(world.get_resource::<acacia_input::Input>().is_none()));
        assert_eq!(acacia_cursor_set_icon(CursorIcon::Default as u8), StatusCode::Ok);
    })
    .expect("no world is bound");
    assert_eq!(weighed_icon(&mut world), CursorIcon::Default);
}

/// The default shape withdraws the script's request, a picture as well as a
/// shape, since the two share it.
#[test]
fn the_default_shape_gives_the_pointer_back() {
    let mut world = world_with_a_pointer_that_takes_every_shape();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_cursor_set_icon(CursorIcon::Crosshair as u8), StatusCode::Ok);
        assert_eq!(acacia_cursor_set_icon(CursorIcon::Default as u8), StatusCode::Ok);
    })
    .expect("no world is bound");
    assert_eq!(weighed_icon(&mut world), CursorIcon::Default);
}

/// The names the managed tests hold the C# enum against are the shapes' own,
/// by number, and stop where the numbers do.
#[test]
fn a_shape_is_named_by_its_number_for_the_managed_tests() {
    let name = |index: i32| {
        let mut buffer = [0u8; 32];
        // SAFETY: `buffer` holds `buffer.len()` writable bytes.
        let required = unsafe { acacia_input_test_cursor_icon_name(index, buffer.as_mut_ptr(), buffer.len() as i32) };
        String::from_utf8(buffer[..required as usize].to_vec()).expect("a shape's name is ASCII")
    };
    for &icon in CursorIcon::ALL {
        assert_eq!(name(icon as i32), format!("{icon:?}"));
    }
    assert_eq!(name(CursorIcon::ALL.len() as i32), "");
    assert_eq!(name(-1), "");
    assert_eq!(name(i32::from(u8::MAX) + 1 + CursorIcon::Pointer as i32), "");
    // SAFETY: a null pointer with no capacity is a size query.
    let required = unsafe { acacia_input_test_cursor_icon_name(CursorIcon::Pointer as i32, std::ptr::null_mut(), 0) };
    assert_eq!(required, "Pointer".len() as i32);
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
        assert_eq!(
            cursor.texture,
            texture_ref_from_parts(TextureRefParts::Runtime(handle.value()))
        );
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

    /// A shape goes to the window through its cursor requests, not around
    /// them: nothing is asked of the window until they are weighed.
    #[test]
    fn a_shape_reaches_the_primary_window_once_its_requests_are_weighed() {
        let mut world = world_with_a_pointer_that_takes_every_shape();
        world.insert_resource(WindowCommands::default());
        enter_world(&mut world, |_| {
            assert_eq!(acacia_cursor_set_icon(CursorIcon::Grab as u8), StatusCode::Ok);
        })
        .expect("no world is bound");
        assert!(queued(&mut world).is_empty());

        let cursor = weighed(&mut world);
        world.insert_resource(cursor);
        assert_eq!(
            queued(&mut world),
            vec![WindowCommand::SetCursorIcon {
                id: PRIMARY_WINDOW_ID,
                icon: CursorIcon::Grab,
            }]
        );
    }

    /// A shape takes the place of the picture the script set before it.
    #[test]
    fn a_shape_replaces_the_scripts_picture() {
        let (mut world, handle) = world_with_texture(2, 2, TextureFormat::Rgba8Unorm);
        world.resource_mut::<PointerCapabilities>().icons = true;
        enter_world(&mut world, |_| {
            assert_eq!(acacia_cursor_set_custom(handle.value(), 0.0, 0.0, 0), StatusCode::Ok);
            assert_eq!(acacia_cursor_set_icon(CursorIcon::Help as u8), StatusCode::Ok);
        })
        .expect("no world is bound");
        let cursor = weighed(&mut world);
        let appearance = cursor
            .window_appearance(PRIMARY_WINDOW_ID.0)
            .expect("the primary window has a cursor");
        assert_eq!((appearance.icon, appearance.image.as_ref()), (CursorIcon::Help, None));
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

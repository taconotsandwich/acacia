use super::*;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, TextureRef};
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::types::FfiTextureRef;

fn ffi_ref(parts: TextureRefParts) -> FfiTextureRef {
    FfiTextureRef::from(texture_ref_from_parts(parts))
}

fn ffi_nil() -> FfiTextureRef {
    FfiTextureRef::from(TextureRef::nil())
}

#[test]
fn unsupported_custom_cursor_does_not_create_pending_state() {
    let mut world = World::new();
    world.insert_resource(PointerCapabilities::default());
    let runtime = ffi_ref(TextureRefParts::RuntimeTexture(42));
    let asset = ffi_ref(TextureRefParts::Texture(AssetId::new()));
    let empty = ffi_nil();
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_cursor_set(Some(&runtime), 0.0, 0.0, 0), StatusCode::Unsupported);
        assert_eq!(acacia_cursor_set(Some(&asset), 0.0, 0.0, 0), StatusCode::Unsupported);
        scope.with_mut(|world| assert!(world.get_resource::<acacia_input::CursorState>().is_none()));
        assert_eq!(acacia_cursor_set(Some(&empty), 0.0, 0.0, 0), StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn malformed_custom_cursor_requests_are_invalid() {
    let empty = ffi_nil();
    let bad_kind = FfiTextureRef {
        kind: 99,
        _pad: [0; 7],
        handle: 0,
        asset_id: [0; 16],
    };
    let dirty_empty = FfiTextureRef {
        kind: 0,
        _pad: [0; 7],
        handle: 7,
        asset_id: [0; 16],
    };
    let render = ffi_ref(TextureRefParts::RuntimeRenderTexture(7));
    let render_asset = ffi_ref(TextureRefParts::RenderTexture(AssetId::new()));

    assert_eq!(acacia_cursor_set(None, 0.0, 0.0, 0), StatusCode::InvalidArgument);
    assert_eq!(
        acacia_cursor_set(Some(&bad_kind), 0.0, 0.0, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cursor_set(Some(&dirty_empty), 0.0, 0.0, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cursor_set(Some(&empty), 0.0, 0.0, 2),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cursor_set(Some(&empty), f32::NAN, 0.0, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cursor_set(Some(&empty), 0.0, f32::INFINITY, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_cursor_set(Some(&render), 0.0, 0.0, 0),
        StatusCode::InvalidArgument
    );
    assert!(peek_last_error().contains("CPU pixels"), "{}", peek_last_error());
    assert_eq!(
        acacia_cursor_set(Some(&render_asset), 0.0, 0.0, 0),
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
    let empty = ffi_nil();
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_cursor_set(Some(&empty), 0.0, 0.0, CursorMode::ForceSoftware as u8),
            StatusCode::Unsupported
        );
        scope.with_mut(|world| assert!(world.get_resource::<acacia_input::CursorState>().is_none()));
    })
    .expect("no world is bound");
}

#[test]
fn a_cursor_picture_without_a_world_is_an_internal_error() {
    let empty = ffi_nil();
    assert_eq!(acacia_cursor_set(Some(&empty), 0.0, 0.0, 0), StatusCode::InternalError);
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
    use acacia_input::cursor::PendingCursorPicture;
    use acacia_window::{CursorIcon, PRIMARY_WINDOW_ID, WindowCommand, WindowCommands};

    fn world_with_custom_images() -> World {
        let mut world = World::new();
        world.insert_resource(PointerCapabilities {
            icons: true,
            custom_images: true,
            ..PointerCapabilities::default()
        });
        let mut cursor = acacia_input::CursorState::new();
        cursor.enable_picture_resolver();
        world.insert_resource(cursor);
        world.insert_resource(WindowCommands::default());
        world
    }

    #[test]
    fn without_picture_resolver_custom_cursor_is_unsupported_while_empty_succeeds() {
        let mut world = World::new();
        world.insert_resource(PointerCapabilities {
            icons: true,
            custom_images: true,
            ..PointerCapabilities::default()
        });
        world.insert_resource(acacia_input::CursorState::new());
        let runtime = ffi_ref(TextureRefParts::RuntimeTexture(42));
        let asset = ffi_ref(TextureRefParts::Texture(AssetId::new()));
        let empty = ffi_nil();

        enter_world(&mut world, |_| {
            assert_eq!(acacia_cursor_set(Some(&runtime), 0.0, 0.0, 0), StatusCode::Unsupported);
            assert!(peek_last_error().contains("acacia-rendering"), "{}", peek_last_error());
            assert_eq!(acacia_cursor_set(Some(&asset), 0.0, 0.0, 0), StatusCode::Unsupported);
            assert_eq!(acacia_cursor_set(Some(&empty), 0.0, 0.0, 0), StatusCode::Ok);
        })
        .expect("no world is bound");
    }

    fn queued(world: &mut World) -> Vec<WindowCommand> {
        acacia_window::sync_input_cursor_commands(world);
        world
            .get_resource::<WindowCommands>()
            .map(|commands| commands.queue.clone())
            .unwrap_or_default()
    }

    #[test]
    fn a_runtime_or_asset_texture_becomes_pending_on_cursor_state() {
        let mut world = world_with_custom_images();
        let runtime_parts = TextureRefParts::RuntimeTexture(42);
        let runtime = ffi_ref(runtime_parts);
        let asset_parts = TextureRefParts::Texture(AssetId::new());
        let asset = ffi_ref(asset_parts);

        enter_world(&mut world, |_| {
            assert_eq!(acacia_cursor_set(Some(&runtime), 1.0, 9.0, 0), StatusCode::Ok);
        })
        .expect("no world is bound");
        assert!(queued(&mut world).is_empty(), "pixels resolve in the host step");
        {
            let cursor = world.resource::<acacia_input::CursorState>();
            assert_eq!(cursor.texture, texture_ref_from_parts(runtime_parts));
            assert_eq!(
                cursor.pending_picture(),
                Some(PendingCursorPicture {
                    window: PRIMARY_WINDOW_ID.value(),
                    texture: texture_ref_from_parts(runtime_parts),
                    hotspot: [1.0, 9.0],
                })
            );
        }

        enter_world(&mut world, |_| {
            assert_eq!(acacia_cursor_set(Some(&asset), 3.0, 4.0, 0), StatusCode::Ok);
        })
        .expect("no world is bound");
        let cursor = world.resource::<acacia_input::CursorState>();
        assert_eq!(cursor.texture, texture_ref_from_parts(asset_parts));
        assert_eq!(
            cursor.pending_picture(),
            Some(PendingCursorPicture {
                window: PRIMARY_WINDOW_ID.value(),
                texture: texture_ref_from_parts(asset_parts),
                hotspot: [3.0, 4.0],
            })
        );
    }

    #[test]
    fn no_texture_puts_the_platform_cursor_back() {
        let mut world = world_with_custom_images();
        let asset = ffi_ref(TextureRefParts::Texture(AssetId::new()));
        let empty = ffi_nil();
        enter_world(&mut world, |_| {
            assert_eq!(acacia_cursor_set_icon(CursorIcon::Pointer as u8), StatusCode::Ok);
            assert_eq!(acacia_cursor_set(Some(&asset), 2.0, 2.0, 0), StatusCode::Ok);
            assert_eq!(acacia_cursor_set(Some(&empty), 0.0, 0.0, 0), StatusCode::Ok);
        })
        .expect("no world is bound");
        {
            let cursor = world.resource::<acacia_input::CursorState>();
            assert!(cursor.texture.is_nil());
            assert!(!cursor.is_picture_pending());
        }
        assert!(
            acacia_input::engine::InputState::of(&world.resource::<acacia_input::Input>())
                .script_cursor_request(PRIMARY_WINDOW_ID.value())
                .is_none()
        );
        assert_eq!(
            queued(&mut world),
            vec![WindowCommand::SetCursorIcon {
                id: PRIMARY_WINDOW_ID,
                icon: CursorIcon::Default,
            }]
        );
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

    /// A shape takes the place of the picture the script set before it,
    /// withdrawing a pending picture before it resolves.
    #[test]
    fn a_shape_replaces_the_scripts_picture() {
        let mut world = world_with_custom_images();
        let asset = ffi_ref(TextureRefParts::Texture(AssetId::new()));
        enter_world(&mut world, |_| {
            assert_eq!(acacia_cursor_set(Some(&asset), 0.0, 0.0, 0), StatusCode::Ok);
            assert_eq!(acacia_cursor_set_icon(CursorIcon::Help as u8), StatusCode::Ok);
        })
        .expect("no world is bound");
        {
            let cursor = world.resource::<acacia_input::CursorState>();
            assert!(cursor.texture.is_nil());
            assert!(!cursor.is_picture_pending());
        }
        let cursor = weighed(&mut world);
        let appearance = cursor
            .window_appearance(PRIMARY_WINDOW_ID.value())
            .expect("the primary window has a cursor");
        assert_eq!((appearance.icon, appearance.image.as_ref()), (CursorIcon::Help, None));
    }
}

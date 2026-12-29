use acacia_core::TextureRef;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_ffi_abi::{copy_truncating, query_out_slice};
use acacia_input::cursor::{CursorIcon, CursorMode, CursorRequest};
use acacia_input::engine::{apply_set_cursor_icon_input, apply_set_cursor_icon_state, check_set_cursor_icon};
use acacia_input::pointer::{PointerCapabilities, PointerOperation, UnsupportedPointerOperation};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{StatusCode, report};

fn pointer_capabilities(world: &acacia_ecs::World) -> PointerCapabilities {
    world
        .get_resource::<PointerCapabilities>()
        .map(|value| *value)
        .unwrap_or_default()
}

/// Tell the script which pointer operation its platform lacks.
fn unsupported(error: UnsupportedPointerOperation) -> StatusCode {
    set_last_error(&error.to_string());
    StatusCode::Unsupported
}

fn check_pointer(world: &acacia_ecs::World, operation: PointerOperation) -> Result<(), StatusCode> {
    pointer_capabilities(world)
        .action(operation)
        .map(|_| ())
        .map_err(unsupported)
}

/// The window a script's cursor request is for: the primary one.
fn primary_window() -> u64 {
    #[cfg(feature = "window")]
    let primary_window = acacia_window::PRIMARY_WINDOW_ID.0;
    #[cfg(not(feature = "window"))]
    let primary_window = 0u64;
    primary_window
}

/// The shape numbered `value`, or `None` for a number no shape has.
fn cursor_icon_from_u8(value: u8) -> Option<CursorIcon> {
    CursorIcon::ALL.iter().copied().find(|icon| *icon as u8 == value)
}

/// Ensure `CursorState` resource exists, inserting a default if absent.
fn ensure_cursor_state(world: &mut acacia_ecs::world::World) -> acacia_ecs::MutRef<'_, acacia_input::CursorState> {
    if world.get_resource::<acacia_input::CursorState>().is_none() {
        world.insert_resource(acacia_input::CursorState::new());
    }
    world.resource_mut::<acacia_input::CursorState>()
}

/// The cursor mode that asks the engine to draw the cursor itself.
const FORCE_SOFTWARE: u8 = 1;

/// Set a custom cursor texture. Pass `texture_handle = 0` to restore the
/// default OS cursor.
///
/// The texture is a CPU-readable RGBA8 `Texture2D` of at most 256x256, and its
/// pixels as they are now become the primary window's pointer: a later edit to
/// the texture does not reach a cursor already set. The engine draws no cursor
/// of its own, so `ForceSoftware` is unsupported.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cursor_set_custom(
    texture_handle: u64,
    hotspot_x: f32,
    hotspot_y: f32,
    mode: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if mode > FORCE_SOFTWARE || !hotspot_x.is_finite() || !hotspot_y.is_finite() {
            set_last_error("invalid cursor mode or hotspot");
            return StatusCode::InvalidArgument;
        }
        if mode == FORCE_SOFTWARE {
            set_last_error("the engine has no software cursor; use CursorMode.Auto");
            return StatusCode::Unsupported;
        }
        match with_world_mut(|world| {
            if let Err(status) = check_pointer(
                world,
                PointerOperation::CustomImage {
                    reset: texture_handle == 0,
                },
            ) {
                return status;
            }
            let primary_window = primary_window();

            let custom_images = world
                .get_resource::<PointerCapabilities>()
                .is_some_and(|caps| caps.custom_images);

            #[cfg(feature = "window")]
            let request = if texture_handle == 0 {
                None
            } else {
                match cursor_picture(world, texture_handle, [hotspot_x, hotspot_y]) {
                    Ok(image) => Some(CursorRequest::Image {
                        image,
                        fallback: CursorIcon::Default,
                    }),
                    Err(status) => return status,
                }
            };

            #[cfg(not(feature = "window"))]
            let request: Option<CursorRequest> = None;

            if let Some(mut input) = world.get_resource_mut::<acacia_input::Input>() {
                acacia_input::engine::InputState::of_mut(&mut input)
                    .set_script_cursor_request(primary_window, request.clone());
            } else if request.is_some() {
                let mut input = acacia_input::engine::InputState::new();
                input.set_script_cursor_request(primary_window, request.clone());
                world.insert_resource(input.into_input());
            }

            let texture_ref = if texture_handle == 0 {
                TextureRef::nil()
            } else {
                texture_ref_from_parts(TextureRefParts::Runtime(texture_handle))
            };
            let cursor_mode = if mode == FORCE_SOFTWARE {
                CursorMode::ForceSoftware
            } else {
                CursorMode::Auto
            };
            let mut cursor = ensure_cursor_state(world);
            cursor.set_custom_for_window(primary_window, texture_ref, hotspot_x, hotspot_y, cursor_mode);
            cursor.finish_pending_picture();
            if texture_handle == 0 {
                cursor.reset_window_appearance(primary_window);
            } else {
                cursor.set_window_appearance(primary_window, request.as_ref(), custom_images);
            }
            StatusCode::Ok
        }) {
            Some(s) => s,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Set the shape of the primary window's pointer to the one numbered `icon`
/// in `CursorIcon`. The shape is the script's standing request, in place of
/// the shape or picture it asked for before: it shows from the next time the
/// window's cursor requests are weighed, where a UI element that owns the
/// pointer outranks it, and the default shape withdraws it.
///
/// A number no shape has is `InvalidArgument`; a shape the platform's
/// pointer cannot take is `Unsupported`, and the request before it stands.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cursor_set_icon(icon: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(icon) = cursor_icon_from_u8(icon) else {
            set_last_error("invalid cursor icon");
            return StatusCode::InvalidArgument;
        };
        match with_world_mut(|world| {
            let icon = match check_set_cursor_icon(pointer_capabilities(world), icon) {
                Ok(icon) => icon,
                Err(error) => return unsupported(error),
            };
            if world.get_resource::<acacia_input::Input>().is_none() {
                world.insert_resource(acacia_input::Input::new());
            }
            apply_set_cursor_icon_input(&mut world.resource_mut::<acacia_input::Input>(), primary_window(), icon);
            if world
                .get_resource::<acacia_input::CursorState>()
                .is_some_and(|cursor| !cursor.texture.is_nil() || cursor.is_picture_pending())
            {
                apply_set_cursor_icon_state(&mut world.resource_mut::<acacia_input::CursorState>(), primary_window());
            }
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Copies the name of the cursor shape numbered `index`, for the managed
/// test suite to hold the C# `CursorIcon` enum against. Returns the required
/// UTF-8 byte count, or zero for a number no shape has.
///
/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable bytes.
///
/// A negative `out_capacity` is refused with the last error set; a null
/// `out_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_test_cursor_icon_name(index: i32, out_ptr: *mut u8, out_capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `out_capacity` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return 0;
            }
        };
        u8::try_from(index)
            .ok()
            .and_then(cursor_icon_from_u8)
            .map_or(0, |icon| {
                copy_truncating(out, format!("{icon:?}").as_bytes()).required as i32
            })
    })
}

/// The pointer picture a runtime texture holds. A hotspot off the picture
/// moves to its nearest edge, as the window does with any picture.
#[cfg(feature = "window")]
fn cursor_picture(
    world: &acacia_ecs::World,
    texture_handle: u64,
    hotspot: [f32; 2],
) -> Result<acacia_input::cursor::WindowCursorImage, StatusCode> {
    use acacia_gpu::TextureFormat;
    use acacia_gpu::runtime_texture::{RuntimeTextureEntry, RuntimeTextureRegistry};
    use acacia_input::cursor::WindowCursorImage;
    use acacia_rhi::Handle;

    let invalid = |message: &str| {
        set_last_error(message);
        StatusCode::InvalidArgument
    };
    let registry = world.get_resource::<RuntimeTextureRegistry>();
    let texture = registry
        .as_deref()
        .and_then(|registry| {
            Handle::<RuntimeTextureEntry>::from_bits(texture_handle).and_then(|handle| registry.get(handle))
        })
        .ok_or_else(|| invalid("cursor texture is not a live Texture2D"))?;
    if !matches!(
        texture.format,
        TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb
    ) {
        return Err(invalid("cursor texture must be RGBA8"));
    }
    let max = u32::from(WindowCursorImage::MAX_SIZE);
    if texture.width > max || texture.height > max {
        return Err(invalid("cursor texture must be at most 256x256"));
    }
    // Both sides fit a u16 now. A float hotspot saturates into the pixel
    // range: below zero is the first pixel, and the picture clamps the far
    // edge.
    WindowCursorImage::new(
        acacia_gpu::engine::RuntimeTextureState::of(texture)
            .cpu_buffer
            .as_slice()
            .into(),
        texture.width as u16,
        texture.height as u16,
        [hotspot[0] as u16, hotspot[1] as u16],
    )
    .ok_or_else(|| invalid("cursor texture holds no CPU pixels"))
}

#[cfg(test)]
#[path = "tests/cursor.rs"]
mod tests;

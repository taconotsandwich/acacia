#[cfg(feature = "window")]
use acacia_input::cursor::CursorIcon;
use acacia_input::cursor::CursorRequest;
use acacia_input::pointer::{PointerCapabilities, PointerOperation};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;

fn check_pointer(world: &acacia_ecs::World, operation: PointerOperation) -> Result<(), StatusCode> {
    let capabilities = world
        .get_resource::<PointerCapabilities>()
        .map(|value| *value)
        .unwrap_or_default();
    capabilities.action(operation).map(|_| ()).map_err(|error| {
        set_last_error(&error.to_string());
        StatusCode::Unsupported
    })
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
            #[cfg(feature = "window")]
            let primary_window = acacia_window::PRIMARY_WINDOW_ID.0;
            #[cfg(not(feature = "window"))]
            let primary_window = 0u64;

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

            let mut cursor = ensure_cursor_state(world);
            cursor.set_custom(texture_handle, hotspot_x, hotspot_y, mode);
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

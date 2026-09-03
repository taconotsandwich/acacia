//! Keyboard focus, element geometry, and showing an element, addressed by
//! authored id.
//!
//! Focus here is the focus a click makes: the same seat, and the same blur and
//! focus actions published to the same stream, so a consumer reading actions
//! cannot tell a programmatic move from a person's. An element that holds no
//! keyboard focus is refused the way every other facet is, which the managed
//! `Try` surface reads as an answer rather than a fault.
//!
//! Geometry is answered in logical window coordinates: the units a window
//! reports a click in, before the display scale turns them into pixels.
//!
//! Showing an element scrolls the boxes above it, so it publishes the same
//! scroll actions a wheel does and reports whether any box had to move.

use super::presentation::{
    element_of, mounted_state, read_element_id, refused, unmounted, validate_canvas,
};
use super::*;

/// Run one command with the document and the action stream in hand.
///
/// These changes publish, so the document being changed and the stream it is
/// published to are needed at the same time. A world holding no stream still
/// carries the change out: publishing is what a consumer reads, not what makes
/// the change.
fn with_stream(
    world: &mut acacia_ecs::World,
    canvas: acacia_core::Entity,
    act: impl FnOnce(
        &mut acacia_ui::MountedUiInstance,
        Option<&mut acacia_ui::UiActionStream>,
    ) -> StatusCode,
) -> StatusCode {
    if let Err(status) = validate_canvas(world, canvas) {
        return status;
    }
    let resources = world.resources();
    let mut stream = resources.borrow_mut::<acacia_ui::UiActionStream>();
    let mut store = resources.borrow_mut::<acacia_ui::UiDocumentStore>();
    let Some(state) = store.as_deref_mut().and_then(|store| store.get_mut(canvas)) else {
        return unmounted();
    };
    act(state, stream.as_deref_mut())
}

/// Check the one output pointer these commands write their answer to.
fn validate_flag_out(out_flag: *mut u8) -> Result<(), StatusCode> {
    if out_flag.is_null() {
        set_last_error("invalid UI presentation output pointer");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
}

/// Report that no world pointer is set, which no command can be carried out
/// without.
fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

/// Seat keyboard focus on the control an authored id names, reporting whether
/// focus moved.
///
/// Asking for the focus an element already holds changes nothing and publishes
/// nothing. An element that holds no keyboard focus -- a plain element, a
/// disabled control, one nothing draws -- is refused, and focus stays where it
/// was.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths, and `out_moved`
/// must be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_try_focus(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    out_moved: *mut u8,
) -> StatusCode {
    if let Err(status) = validate_flag_out(out_moved) {
        return status;
    }
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        with_stream(world, canvas, |state, stream| {
            let element = match element_of(state, &element_id) {
                Ok(element) => element,
                Err(status) => return status,
            };
            match acacia_ui::try_presentation_focus(state, stream, canvas, element) {
                Ok(moved) => {
                    unsafe {
                        *out_moved = u8::from(moved);
                    }
                    StatusCode::Ok
                }
                Err(error) => refused(&element_id, "focus", error),
            }
        })
    })
    .unwrap_or_else(no_world)
}

/// Take keyboard focus off whatever holds it, reporting whether focus moved.
///
/// # Safety
///
/// `out_moved` must be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_clear_focus(
    canvas_entity: FfiEntity,
    out_moved: *mut u8,
) -> StatusCode {
    if let Err(status) = validate_flag_out(out_moved) {
        return status;
    }
    with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        with_stream(world, canvas, |state, stream| {
            let moved = acacia_ui::clear_presentation_focus(state, stream, canvas);
            unsafe {
                *out_moved = u8::from(moved);
            }
            StatusCode::Ok
        })
    })
    .unwrap_or_else(no_world)
}

/// Move keyboard focus one step, reporting whether it moved.
///
/// `Next` and `Previous` walk the elements that can hold focus in authored
/// order and wrap, so a document with one such element reports no move. The
/// four spatial directions have no order to walk yet and report no move either.
///
/// # Safety
///
/// `out_moved` must be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_move_focus(
    canvas_entity: FfiEntity,
    direction: u32,
    out_moved: *mut u8,
) -> StatusCode {
    if let Err(status) = validate_flag_out(out_moved) {
        return status;
    }
    let Some(direction) = acacia_ui::UiFocusDirection::from_u32(direction) else {
        set_last_error(&format!("unknown UI focus direction `{direction}`"));
        return StatusCode::InvalidArgument;
    };
    with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        with_stream(world, canvas, |state, stream| {
            let moved = acacia_ui::move_presentation_focus(state, stream, canvas, direction);
            unsafe {
                *out_moved = u8::from(moved.is_some());
            }
            StatusCode::Ok
        })
    })
    .unwrap_or_else(no_world)
}

/// Read one scroll alignment discriminant, naming the axis it was given for.
fn read_alignment(value: u32, axis: &str) -> Result<acacia_ui::UiScrollAlignment, StatusCode> {
    acacia_ui::UiScrollAlignment::from_u32(value).ok_or_else(|| {
        set_last_error(&format!("unknown UI {axis} scroll alignment `{value}`"));
        StatusCode::InvalidArgument
    })
}

/// Scroll every box between the element an authored id names and the root
/// until the element is shown, reporting whether any of them moved.
///
/// The alignments say where the element comes to rest: `block` down the page
/// and `inline` across it. `Nearest` moves as little as it can and moves
/// nothing at all when the element is already shown, which is what makes this
/// cheap enough to ask for every time the focus moves.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths, and `out_moved`
/// must be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_scroll_into_view(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    block: u32,
    inline: u32,
    out_moved: *mut u8,
) -> StatusCode {
    if let Err(status) = validate_flag_out(out_moved) {
        return status;
    }
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    let block = match read_alignment(block, "block") {
        Ok(alignment) => alignment,
        Err(status) => return status,
    };
    let inline = match read_alignment(inline, "inline") {
        Ok(alignment) => alignment,
        Err(status) => return status,
    };
    with_world_mut(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        with_stream(world, canvas, |state, stream| {
            let element = match element_of(state, &element_id) {
                Ok(element) => element,
                Err(status) => return status,
            };
            match acacia_ui::try_presentation_scroll_into_view(
                state, stream, canvas, element, block, inline,
            ) {
                Ok(moved) => {
                    unsafe {
                        *out_moved = u8::from(moved);
                    }
                    StatusCode::Ok
                }
                Err(error) => refused(&element_id, "scroll into view", error),
            }
        })
    })
    .unwrap_or_else(no_world)
}

/// Read the box an authored id occupies on its window.
///
/// An element the layout has placed nowhere -- a document no pass has laid out,
/// a canvas drawn in the world rather than on a window -- is refused rather
/// than answered with a box it does not have.
///
/// # Safety
///
/// String pointers must be valid for their declared lengths, and every output
/// pointer must be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_ui_presentation_get_element_rect(
    canvas_entity: FfiEntity,
    element_id_ptr: *const u8,
    element_id_len: i32,
    out_window: *mut u64,
    out_x: *mut f32,
    out_y: *mut f32,
    out_width: *mut f32,
    out_height: *mut f32,
) -> StatusCode {
    if out_window.is_null()
        || out_x.is_null()
        || out_y.is_null()
        || out_width.is_null()
        || out_height.is_null()
    {
        set_last_error("invalid UI element rect output pointers");
        return StatusCode::InvalidArgument;
    }
    let element_id = match read_element_id(element_id_ptr, element_id_len) {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_world(|world| {
        let canvas = acacia_core::Entity::from(canvas_entity);
        let state = match mounted_state(world, canvas) {
            Ok(state) => state,
            Err(status) => return status,
        };
        let element = match element_of(&state, &element_id) {
            Ok(element) => element,
            Err(status) => return status,
        };
        match acacia_ui::presentation_element_rect(world, &state, element) {
            Ok(rect) => {
                unsafe {
                    *out_window = rect.window;
                    *out_x = rect.x;
                    *out_y = rect.y;
                    *out_width = rect.width.get();
                    *out_height = rect.height.get();
                }
                StatusCode::Ok
            }
            Err(error) => refused(&element_id, "element rect", error),
        }
    })
    .unwrap_or_else(no_world)
}

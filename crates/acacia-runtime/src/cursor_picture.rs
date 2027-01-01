//! Resolves the script's custom cursor [`TextureRef`] in [`CursorState`] into a
//! [`WindowCursorImage`] and posts it onto [`Input`] before `input_poll`
//! resolves window cursors.

use acacia_app::App;
use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_core::{AssetId, AssetState, TextureRef};
use acacia_ecs::{Phase, Resource, World};
use acacia_image::Texture;
use acacia_input::Input;
use acacia_input::cursor::{CursorIcon, CursorRequest, CursorState, WindowCursorImage};
use acacia_input::engine::InputState;
use acacia_loader::{AssetServer, Handle as AssetHandle};
use acacia_render::{TextureResolveError, resolve_rgba8_pixels, texture_asset_handle};

/// `EarlyUpdate` schedule set where [`resolve_script_cursor_picture`] runs
/// before [`acacia_input::INPUT_POLL_SET`].
pub(crate) const SCRIPT_CURSOR_RESOLVE_SET: &str = "script_cursor_resolve";

/// Upper bound on distinct failed references remembered to suppress repeat
/// warnings.
const MAX_WARNED_REFS: usize = 256;

/// Host bookkeeping for [`resolve_script_cursor_picture`]: keeps an imported
/// texture asset resident while [`CursorState::texture`] holds it, and records
/// failed references so each bad reference warns once.
#[derive(Default)]
struct ScriptCursorPictureState {
    held_asset: Option<(AssetId, AssetHandle<Texture>)>,
    warned: Vec<TextureRef>,
}

impl Resource for ScriptCursorPictureState {}

/// Schedule [`resolve_script_cursor_picture`] ahead of `input_poll` and mark
/// [`CursorState`] so scripts know custom cursor pictures can resolve.
pub(crate) fn install_script_cursor_resolver(app: &mut App) {
    if app.world.get_resource::<CursorState>().is_none() {
        app.add_resource(CursorState::new());
    }
    app.world.resource_mut::<CursorState>().enable_picture_resolver();
    app.add_exclusive_system_to_set(
        Phase::EarlyUpdate,
        SCRIPT_CURSOR_RESOLVE_SET,
        resolve_script_cursor_picture,
    );
    app.schedule.configure_set_order(
        Phase::EarlyUpdate,
        SCRIPT_CURSOR_RESOLVE_SET,
        acacia_input::INPUT_POLL_SET,
    );
}

/// Resolve any pending script cursor picture in [`CursorState`] and post it
/// onto [`Input`].
///
/// An idle frame borrows neither [`CursorState`] nor [`Input`] mutably, so
/// their ECS change stamps stay untouched.
pub(crate) fn resolve_script_cursor_picture(world: &mut World) {
    let (slot_texture, pending) = {
        let Some(cursor) = world.get_resource::<CursorState>() else {
            return;
        };
        (cursor.texture, cursor.pending_picture())
    };

    let slot_asset = match texture_ref_parts(slot_texture) {
        TextureRefParts::Texture(id) => Some(id),
        _ => None,
    };
    let release_held = world
        .get_resource::<ScriptCursorPictureState>()
        .is_some_and(|state| state.held_asset.as_ref().is_some_and(|(id, _)| Some(*id) != slot_asset));
    if release_held {
        world.resource_mut::<ScriptCursorPictureState>().held_asset = None;
    }

    let Some(pending) = pending else {
        return;
    };

    if let TextureRefParts::Texture(id) = texture_ref_parts(pending.texture) {
        hold_asset(world, id);
    }

    let max_side = u32::from(WindowCursorImage::MAX_SIZE);
    let resolved = resolve_rgba8_pixels(world, pending.texture, max_side).and_then(|pixels| {
        let width = u16::try_from(pixels.width).map_err(|_| TextureResolveError::DimensionsOutOfRange {
            texture: pending.texture,
            width: pixels.width,
            height: pixels.height,
            max_side,
        })?;
        let height = u16::try_from(pixels.height).map_err(|_| TextureResolveError::DimensionsOutOfRange {
            texture: pending.texture,
            width: pixels.width,
            height: pixels.height,
            max_side,
        })?;
        // A float hotspot saturates into the pixel range: below zero clamps to
        // pixel 0, and `WindowCursorImage::new` clamps the far edge.
        let hotspot = [pending.hotspot[0] as u16, pending.hotspot[1] as u16];
        WindowCursorImage::new(pixels.rgba, width, height, hotspot)
            .ok_or(TextureResolveError::IncompletePixelData(pending.texture))
    });

    match resolved {
        Ok(image) => {
            let request = Some(CursorRequest::Image {
                image,
                fallback: CursorIcon::Default,
            });
            post_script_cursor_request_if_changed(world, pending.window, request);
            world.resource_mut::<CursorState>().finish_pending_picture();
        }
        Err(error) if is_loading(&error) => {}
        Err(error) => {
            drop_held_asset(world);
            warn_once(world, pending.texture, &error);
            post_script_cursor_request_if_changed(world, pending.window, None);
            world.resource_mut::<CursorState>().finish_pending_picture();
        }
    }
}

fn is_loading(error: &TextureResolveError) -> bool {
    matches!(
        error,
        TextureResolveError::AssetNotLoaded {
            state: AssetState::NotLoaded | AssetState::Loading,
            ..
        }
    )
}

fn hold_asset(world: &mut World, id: AssetId) {
    let already_held = world
        .get_resource::<ScriptCursorPictureState>()
        .is_some_and(|state| state.held_asset.as_ref().is_some_and(|(held, _)| *held == id));
    if already_held {
        return;
    }
    let handle = world
        .get_resource::<AssetServer>()
        .and_then(|server| texture_asset_handle(&server, id).ok());
    let Some(handle) = handle else {
        return;
    };
    ensure_state(world).held_asset = Some((id, handle));
}

fn drop_held_asset(world: &mut World) {
    if world
        .get_resource::<ScriptCursorPictureState>()
        .is_some_and(|state| state.held_asset.is_some())
    {
        world.resource_mut::<ScriptCursorPictureState>().held_asset = None;
    }
}

fn warn_once(world: &mut World, texture: TextureRef, error: &TextureResolveError) {
    let already_warned = world
        .get_resource::<ScriptCursorPictureState>()
        .is_some_and(|state| state.warned.contains(&texture));
    if already_warned {
        return;
    }
    tracing::warn!(
        ?texture,
        reason = %error,
        "custom cursor picture failed to resolve; using default cursor"
    );
    let mut state = ensure_state(world);
    if state.warned.len() == MAX_WARNED_REFS {
        state.warned.remove(0);
    }
    state.warned.push(texture);
}

fn ensure_state(world: &mut World) -> acacia_ecs::MutRef<'_, ScriptCursorPictureState> {
    if world.get_resource::<ScriptCursorPictureState>().is_none() {
        world.insert_resource(ScriptCursorPictureState::default());
    }
    world.resource_mut::<ScriptCursorPictureState>()
}

fn post_script_cursor_request_if_changed(world: &mut World, window: u64, request: Option<CursorRequest>) {
    let unchanged = world
        .get_resource::<Input>()
        .is_some_and(|input| InputState::of(&input).script_cursor_request(window) == request.as_ref());
    if unchanged {
        return;
    }
    if let Some(mut input) = world.get_resource_mut::<Input>() {
        InputState::of_mut(&mut input).set_script_cursor_request(window, request);
    }
}

#[cfg(test)]
#[path = "tests/cursor_picture.rs"]
mod tests;

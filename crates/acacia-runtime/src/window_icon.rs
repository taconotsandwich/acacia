//! Resolves pending script window icon [`TextureRef`]s in [`WindowIcons`] into
//! RGBA8 [`WindowIconImage`]s and queues [`WindowCommand::SetIcon`] for the
//! window backend.

use std::collections::BTreeMap;

use acacia_app::App;
use acacia_core::engine::{TextureRefParts, texture_ref_parts};
use acacia_core::{AssetId, AssetState, TextureRef, WindowId};
use acacia_ecs::{Phase, Resource, World};
use acacia_image::Texture;
use acacia_loader::{AssetServer, Handle as AssetHandle};
use acacia_render::{TextureResolveError, resolve_rgba8_pixels, texture_asset_handle};
use acacia_window::{WindowCommands, WindowIconImage, WindowIcons, Windows};

/// Upper bound on distinct failed references remembered to suppress repeat
/// warnings.
const MAX_WARNED_REFS: usize = 256;

/// Host bookkeeping for [`resolve_script_window_icons`]: keeps imported
/// texture assets resident while [`WindowIcons`] holds them per window, and
/// remembers failed references so each bad reference warns once.
#[derive(Default)]
struct ScriptWindowIconState {
    held_assets: BTreeMap<WindowId, (AssetId, AssetHandle<Texture>)>,
    warned: Vec<TextureRef>,
}

impl Resource for ScriptWindowIconState {}

/// Schedule [`resolve_script_window_icons`] in `EarlyUpdate` and mark
/// [`WindowIcons`] so scripts know custom window icons can resolve.
pub(crate) fn install_script_window_icon_resolver(app: &mut App) {
    if app.world.get_resource::<WindowIcons>().is_none() {
        app.add_resource(WindowIcons::default());
    }
    app.world.resource_mut::<WindowIcons>().enable_resolver();
    app.add_exclusive_system(Phase::EarlyUpdate, resolve_script_window_icons);
}

/// Resolve any pending script window icon in [`WindowIcons`] and queue
/// [`WindowCommand::SetIcon`] on [`WindowCommands`].
///
/// An idle frame borrows neither [`WindowIcons`] nor [`WindowCommands`]
/// mutably, so their ECS change stamps stay untouched.
pub(crate) fn resolve_script_window_icons(world: &mut World) {
    let (stale, pending) = {
        let Some(icons) = world.get_resource::<WindowIcons>() else {
            return;
        };
        let stale: Vec<WindowId> = world
            .get_resource::<ScriptWindowIconState>()
            .map(|state| {
                state
                    .held_assets
                    .iter()
                    .filter_map(|(&window_id, (held_id, _))| {
                        let current = match texture_ref_parts(icons.texture(window_id)) {
                            TextureRefParts::Texture(id) => Some(id),
                            _ => None,
                        };
                        (current != Some(*held_id)).then_some(window_id)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let pending = if icons.has_pending() {
            icons.pending()
        } else {
            Vec::new()
        };
        (stale, pending)
    };
    if !stale.is_empty() {
        let mut state = world.resource_mut::<ScriptWindowIconState>();
        for window_id in stale {
            state.held_assets.remove(&window_id);
        }
    }
    if pending.is_empty() {
        return;
    }

    for (window_id, texture) in pending {
        let exists = world
            .get_resource::<Windows>()
            .is_none_or(|windows| windows.contains(window_id));
        if !exists {
            drop_held_asset(world, window_id);
            world.resource_mut::<WindowIcons>().remove_window(window_id);
            continue;
        }

        if let TextureRefParts::Texture(id) = texture_ref_parts(texture) {
            hold_asset(world, window_id, id);
        }

        let max_side = WindowIconImage::MAX_SIZE;
        let resolved = resolve_rgba8_pixels(world, texture, max_side).and_then(|pixels| {
            WindowIconImage::new(pixels.rgba, pixels.width, pixels.height)
                .ok_or(TextureResolveError::IncompletePixelData(texture))
        });

        match resolved {
            Ok(image) => {
                if let Some(mut commands) = world.get_resource_mut::<WindowCommands>() {
                    commands.set_icon_for(window_id, Some(image));
                }
                world.resource_mut::<WindowIcons>().finish_pending(window_id, texture);
            }
            Err(error) if is_loading(&error) => {}
            Err(error) => {
                drop_held_asset(world, window_id);
                warn_once(world, texture, &error);
                if let Some(mut commands) = world.get_resource_mut::<WindowCommands>() {
                    commands.set_icon_for(window_id, None);
                }
                world.resource_mut::<WindowIcons>().finish_pending(window_id, texture);
            }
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

fn hold_asset(world: &mut World, window_id: WindowId, id: AssetId) {
    let already_held = world
        .get_resource::<ScriptWindowIconState>()
        .is_some_and(|state| state.held_assets.get(&window_id).is_some_and(|(held, _)| *held == id));
    if already_held {
        return;
    }
    let handle = world
        .get_resource::<AssetServer>()
        .and_then(|server| texture_asset_handle(&server, id).ok());
    let Some(handle) = handle else {
        return;
    };
    ensure_state(world).held_assets.insert(window_id, (id, handle));
}

fn drop_held_asset(world: &mut World, window_id: WindowId) {
    if world
        .get_resource::<ScriptWindowIconState>()
        .is_some_and(|state| state.held_assets.contains_key(&window_id))
    {
        world
            .resource_mut::<ScriptWindowIconState>()
            .held_assets
            .remove(&window_id);
    }
}

fn warn_once(world: &mut World, texture: TextureRef, error: &TextureResolveError) {
    let already_warned = world
        .get_resource::<ScriptWindowIconState>()
        .is_some_and(|state| state.warned.contains(&texture));
    if already_warned {
        return;
    }
    tracing::warn!(
        ?texture,
        reason = %error,
        "window icon texture failed to resolve; restoring default icon"
    );
    let mut state = ensure_state(world);
    if state.warned.len() == MAX_WARNED_REFS {
        state.warned.remove(0);
    }
    state.warned.push(texture);
}

fn ensure_state(world: &mut World) -> acacia_ecs::MutRef<'_, ScriptWindowIconState> {
    if world.get_resource::<ScriptWindowIconState>().is_none() {
        world.insert_resource(ScriptWindowIconState::default());
    }
    world.resource_mut::<ScriptWindowIconState>()
}

#[cfg(test)]
#[path = "tests/window_icon.rs"]
mod tests;

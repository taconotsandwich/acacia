use std::cell::Cell;

use crate::overlays::overlay_get_sprite_renderer;
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_render2d::{SpriteRenderer, SpriteRendererError, engine};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{with_alive_entity, write_world};
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};
use acacia_scripting_core::{FfiEntity, StatusCode};

pub(super) const SPRITE_RENDERER_NO_ERROR: u8 = u8::MAX;

thread_local! {
    static LAST_SPRITE_RENDERER_ERROR: Cell<Option<SpriteRendererError>> = const { Cell::new(None) };
}

pub(super) fn clear_last_sprite_renderer_error() {
    LAST_SPRITE_RENDERER_ERROR.with(|slot| slot.set(None));
}

pub(super) fn record_sprite_renderer_error(err: SpriteRendererError) -> StatusCode {
    LAST_SPRITE_RENDERER_ERROR.with(|slot| slot.set(Some(err)));
    set_last_error(&err.to_string());
    StatusCode::InvalidArgument
}

const fn error_ordinal(err: SpriteRendererError) -> u8 {
    match err {
        SpriteRendererError::InvalidSize => 0,
        _ => u8::MAX - 1,
    }
}

pub(super) fn last_sprite_renderer_error_ordinal() -> u8 {
    LAST_SPRITE_RENDERER_ERROR.with(|slot| slot.get().map_or(SPRITE_RENDERER_NO_ERROR, error_ordinal))
}

fn sprite_renderer_for_alive(world: &World, entity: Entity) -> Result<SpriteRenderer, StatusCode> {
    let pending = is_deferred().then(|| overlay_get_sprite_renderer(entity)).flatten();
    let renderer = match pending.and_then(|pending| pending.present) {
        Some(false) => None,
        Some(true) => pending
            .and_then(|pending| pending.sprite)
            .map(|id| SpriteRenderer::new(acacia_loader::Handle::new(id))),
        None => world
            .get_component::<SpriteRenderer>(entity)
            .map(|renderer| renderer.clone()),
    };
    let Some(mut renderer) = renderer else {
        set_last_error("entity has no SpriteRenderer");
        return Err(StatusCode::ComponentNotFound);
    };
    if let Some(pending) = pending {
        if let Some(sprite) = pending.sprite {
            renderer.set_sprite(acacia_loader::Handle::new(sprite));
        }
        if let Some(color) = pending.color {
            renderer.set_color(color);
        }
        if let Some(fill) = pending.fill {
            renderer.set_fill(fill);
        }
        if let Some(flip) = pending.flip_x {
            renderer.set_flip_x(flip);
        }
        if let Some(flip) = pending.flip_y {
            renderer.set_flip_y(flip);
        }
        if let Some(visible) = pending.visible {
            renderer.set_visible(visible);
        }
        if let Some(layer) = pending.sort_layer {
            renderer.set_sort_layer(layer);
        }
        if let Some(order) = pending.sort_order {
            renderer.set_sort_order(order);
        }
        if let Some(draw_mode) = pending.draw_mode {
            engine::apply_set_draw_mode(&mut renderer, draw_mode);
        }
        if let Some(size) = pending.size {
            engine::apply_set_size(&mut renderer, size);
        }
        if let Some(filter_mode) = pending.filter_mode {
            engine::apply_set_filter_mode(&mut renderer, filter_mode);
        }
        if let Some(mask_interaction) = pending.mask_interaction {
            renderer.set_mask_interaction(mask_interaction);
        }
        if let Some(material) = pending.material {
            renderer.set_material(material.map(acacia_loader::Handle::new));
        }
    }
    Ok(renderer)
}

pub(super) fn read_sprite_renderer(entity: FfiEntity) -> Result<SpriteRenderer, StatusCode> {
    with_alive_entity(entity.into(), sprite_renderer_for_alive)
}

pub(super) fn update_sprite_renderer(
    entity: FfiEntity,
    record: impl FnOnce(Entity),
    update: impl FnOnce(&mut SpriteRenderer) + Send + Sync + 'static,
) -> StatusCode {
    clear_last_sprite_renderer_error();
    if let Err(status) = read_sprite_renderer(entity) {
        return status;
    }
    let entity = Entity::from(entity);
    let write = move |world: &mut World| {
        if let Some(mut renderer) = world.get_component_mut::<SpriteRenderer>(entity) {
            update(&mut renderer);
        }
    };
    if is_deferred() {
        record(entity);
        push_world_command(write);
    } else {
        write_world(write);
    }
    StatusCode::Ok
}

pub(super) fn checked_update_sprite_renderer<V>(
    entity: FfiEntity,
    check: impl FnOnce(&SpriteRenderer) -> Result<V, SpriteRendererError>,
    record: impl FnOnce(Entity, V),
    apply: impl Fn(&mut SpriteRenderer, V) + Send + Sync + 'static,
) -> StatusCode
where
    V: Copy + Send + Sync + 'static,
{
    clear_last_sprite_renderer_error();
    let current = match read_sprite_renderer(entity) {
        Ok(renderer) => renderer,
        Err(status) => return status,
    };
    let validated = match check(&current) {
        Ok(value) => value,
        Err(err) => return record_sprite_renderer_error(err),
    };
    let entity = Entity::from(entity);
    if is_deferred() {
        record(entity, validated);
        push_world_command(move |world| {
            if world.is_alive(entity)
                && let Some(mut renderer) = world.get_component_mut::<SpriteRenderer>(entity)
            {
                apply(&mut renderer, validated);
            }
        });
        return StatusCode::Ok;
    }
    write_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(mut renderer) = world.get_component_mut::<SpriteRenderer>(entity) else {
            set_last_error("entity has no SpriteRenderer");
            return StatusCode::ComponentNotFound;
        };
        apply(&mut renderer, validated);
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

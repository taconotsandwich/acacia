use crate::overlays::overlay_get_sprite_renderer;
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_render2d::{FLAG_FLIP_X, FLAG_FLIP_Y, FLAG_VISIBLE, SpriteRenderer};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{with_alive_entity, write_world};
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};
use acacia_scripting_core::{FfiEntity, StatusCode};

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
            renderer.sprite = acacia_loader::Handle::new(sprite);
        }
        if let Some(color) = pending.color {
            renderer.color = color;
        }
        if let Some(fill) = pending.fill {
            renderer.fill = fill;
        }
        if let Some(flip) = pending.flip_x {
            renderer.flags.set(FLAG_FLIP_X, flip);
        }
        if let Some(flip) = pending.flip_y {
            renderer.flags.set(FLAG_FLIP_Y, flip);
        }
        if let Some(visible) = pending.visible {
            renderer.flags.set(FLAG_VISIBLE, visible);
        }
        if let Some(order) = pending.order_in_layer {
            renderer.order_in_layer = order;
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
    if let Err(status) = read_sprite_renderer(entity) {
        return status;
    }
    let entity = Entity::from(entity);
    let write = move |world: &mut World| {
        if let Some(renderer) = world.get_component_mut::<SpriteRenderer>(entity) {
            update(renderer);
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

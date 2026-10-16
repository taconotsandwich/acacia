pub(super) fn exists(
    world: &acacia_ecs::world::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    let _ = (world, entity);

    match kind {
        32 => gated_component_exists!(
            32,
            feature = "acacia-rendering2d",
            acacia_render2d::SpriteRenderer,
            {
                use acacia_scripting_core::script_commands::{
                    is_deferred, overlay_get_sprite_renderer,
                };
                is_deferred()
                    .then(|| overlay_get_sprite_renderer(entity))
                    .flatten()
                    .and_then(|pending| pending.present)
                    .unwrap_or_else(|| {
                        world
                            .get_component::<acacia_render2d::SpriteRenderer>(entity)
                            .is_some()
                    })
            }
        ),
        34 => gated_component_exists!(
            34,
            feature = "acacia-rendering2d",
            acacia_render2d::Camera2D,
            world
                .get_component::<acacia_render2d::Camera2D>(entity)
                .is_some()
        ),
        36 => gated_component_exists!(
            36,
            feature = "acacia-animation2d",
            acacia_animation2d::Animator2D,
            world
                .get_component::<acacia_animation2d::Animator2D>(entity)
                .is_some()
        ),
        37 => gated_component_exists!(
            37,
            feature = "acacia-lighting2d",
            acacia_light2d::PointLight2D,
            world
                .get_component::<acacia_light2d::PointLight2D>(entity)
                .is_some()
        ),
        38 => gated_component_exists!(
            38,
            feature = "acacia-lighting2d",
            acacia_light2d::DirectionalLight2D,
            world
                .get_component::<acacia_light2d::DirectionalLight2D>(entity)
                .is_some()
        ),
        39 => gated_component_exists!(
            39,
            feature = "acacia-lighting2d",
            acacia_light2d::AmbientLight2D,
            world
                .get_component::<acacia_light2d::AmbientLight2D>(entity)
                .is_some()
        ),
        40 => gated_component_exists!(
            40,
            feature = "acacia-lighting2d",
            acacia_light2d::ShadowCaster2D,
            world
                .get_component::<acacia_light2d::ShadowCaster2D>(entity)
                .is_some()
        ),
        61 => gated_component_exists!(
            61,
            feature = "acacia-tilemap",
            acacia_tilemap::Tilemap2D,
            world
                .get_component::<acacia_tilemap::Tilemap2D>(entity)
                .is_some()
        ),
        _ => None,
    }
}

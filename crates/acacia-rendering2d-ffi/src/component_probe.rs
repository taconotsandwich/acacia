macro_rules! component_exists {
    ($kind:literal, $ty:ty, $exists:expr) => {{
        const _: () = assert!(
            <$ty as acacia_ecs::Component>::ENABLEABLE
                == acacia_scripting_ffi::ffi::component_probe::managed_component_enableable($kind),
            concat!(
                "the bindgen enableable flag of managed component kind ",
                stringify!($kind),
                " disagrees with the enablement ",
                stringify!($ty),
                " declares"
            )
        );
        Some((acacia_core::ComponentTypeId::of::<$ty>(), $exists))
    }};
}

pub(crate) fn exists(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    kind: u32,
) -> Option<(acacia_core::ComponentTypeId, bool)> {
    match kind {
        32 => component_exists!(32, acacia_render2d::SpriteRenderer, {
            use crate::overlays::overlay_get_sprite_renderer;
            use acacia_scripting_core::script_commands::is_deferred;

            is_deferred()
                .then(|| overlay_get_sprite_renderer(entity))
                .flatten()
                .and_then(|pending| pending.present)
                .unwrap_or_else(|| {
                    world
                        .get_component::<acacia_render2d::SpriteRenderer>(entity)
                        .is_some()
                })
        }),
        34 => component_exists!(
            34,
            acacia_render2d::Camera2D,
            world
                .get_component::<acacia_render2d::Camera2D>(entity)
                .is_some()
        ),
        _ => None,
    }
}

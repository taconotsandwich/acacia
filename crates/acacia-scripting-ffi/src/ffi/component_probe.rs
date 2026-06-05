use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiEntity, StatusCode};

include!("../../../../bindings/output/managed_component_kinds.rs");

/// Return `Ok` when the entity has the requested managed component wrapper.
///
/// This is intentionally a probe rather than a data getter. It lets C# wrapper
/// construction fail closed instead of fabricating a component object for an
/// entity that does not actually carry that native component.
#[no_mangle]
pub extern "C" fn acacia_component_exists(entity: FfiEntity, kind: u32) -> StatusCode {
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let exists = match managed_component_exists(world, e, kind) {
            Some(exists) => exists,
            None => {
                set_last_error("unknown managed component kind");
                return StatusCode::InvalidArgument;
            }
        };

        if exists {
            StatusCode::Ok
        } else {
            set_last_error("entity does not have requested managed component");
            StatusCode::ComponentNotFound
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Return the first native managed-component wrapper kind on an entity within a category.
///
/// Category IDs are generated from managed component metadata:
/// 0 = Component, followed by generated base categories such as Renderer, Collider, and Joint.
#[no_mangle]
pub extern "C" fn acacia_component_first(
    entity: FfiEntity,
    category: u32,
    out_kind: *mut u32,
) -> StatusCode {
    if out_kind.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    if !managed_component_category_exists(category) {
        set_last_error("unknown managed component category");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let Some(kind) = managed_component_first(world, e, category) else {
            set_last_error("entity does not have a component in requested category");
            return StatusCode::ComponentNotFound;
        };

        unsafe {
            *out_kind = kind;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Count native managed-component wrapper kinds on an entity within a category.
#[no_mangle]
pub extern "C" fn acacia_component_count(
    entity: FfiEntity,
    category: u32,
    out_count: *mut u32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    if !managed_component_category_exists(category) {
        set_last_error("unknown managed component category");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let count = managed_component_count(world, e, category).unwrap_or_default();
        unsafe {
            *out_count = count;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Return one native managed-component wrapper kind by category-local index.
#[no_mangle]
pub extern "C" fn acacia_component_at(
    entity: FfiEntity,
    category: u32,
    index: u32,
    out_kind: *mut u32,
) -> StatusCode {
    if out_kind.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    if !managed_component_category_exists(category) {
        set_last_error("unknown managed component category");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }

        let Some(kind) = managed_component_at(world, e, category, index) else {
            set_last_error("component category index is out of range");
            return StatusCode::ComponentNotFound;
        };

        unsafe {
            *out_kind = kind;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::{LocalTransform2D, LocalTransform3D, World};

    const COMPONENT_CATEGORY: u32 = 0;
    const COLLIDER_2D_CATEGORY: u32 = 1;
    const RENDERER_3D_CATEGORY: u32 = 7;
    const PARTICLE_EMITTER_KIND: u32 = 31;
    const TRANSFORM_3D_KIND: u32 = 33;
    const CAMERA_2D_KIND: u32 = 34;
    const RIGIDBODY_2D_KIND: u32 = 35;
    const CIRCLE_COLLIDER_2D_KIND: u32 = 43;
    const TRANSFORM_2D_KIND: u32 = 53;
    const PARTICLE_SYSTEM_RENDERER_3D_KIND: u32 = 60;

    #[test]
    fn generated_probe_splits_transform_3d_and_transform_2d() {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<LocalTransform2D>("LocalTransform2D");

        let three_d = world.spawn();
        world.add_component(three_d, LocalTransform3D::identity());

        let two_d = world.spawn();
        world.add_component(two_d, LocalTransform2D::identity());

        let bare = world.spawn();

        assert_eq!(
            managed_component_exists(&world, three_d, TRANSFORM_3D_KIND),
            Some(true)
        );
        assert_eq!(
            managed_component_exists(&world, three_d, TRANSFORM_2D_KIND),
            Some(false)
        );
        assert_eq!(
            managed_component_exists(&world, two_d, TRANSFORM_2D_KIND),
            Some(true)
        );
        assert_eq!(
            managed_component_exists(&world, two_d, TRANSFORM_3D_KIND),
            Some(false)
        );
        assert_eq!(
            managed_component_exists(&world, bare, TRANSFORM_3D_KIND),
            Some(false)
        );
        assert_eq!(
            managed_component_exists(&world, bare, TRANSFORM_2D_KIND),
            Some(false)
        );
    }

    #[test]
    fn generated_component_category_counts_transform() {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");

        let entity = world.spawn();
        world.add_component(entity, LocalTransform3D::identity());

        assert_eq!(
            managed_component_count(&world, entity, COMPONENT_CATEGORY),
            Some(1)
        );
        assert_eq!(
            managed_component_at(&world, entity, COMPONENT_CATEGORY, 0),
            Some(TRANSFORM_3D_KIND)
        );
    }

    #[test]
    fn generated_probe_exposes_2d_components_and_categories() {
        let mut world = World::new();
        world.register_component::<acacia_sprite::Camera2D>("Camera2D");
        world.register_component::<acacia_physics2d::Rigidbody2D>("Rigidbody2D");
        world.register_component::<acacia_physics2d::Collider2D>("Collider2D");

        let camera = world.spawn();
        world.add_component(camera, acacia_sprite::Camera2D::default());

        let body = world.spawn();
        world.add_component(body, acacia_physics2d::Rigidbody2D::default());

        let collider = world.spawn();
        world.add_component(collider, acacia_physics2d::Collider2D::circle(1.0));

        assert_eq!(
            managed_component_exists(&world, camera, CAMERA_2D_KIND),
            Some(true)
        );
        assert_eq!(
            managed_component_exists(&world, body, RIGIDBODY_2D_KIND),
            Some(true)
        );
        assert_eq!(
            managed_component_exists(&world, collider, CIRCLE_COLLIDER_2D_KIND),
            Some(true)
        );
        assert_eq!(
            managed_component_first(&world, collider, COLLIDER_2D_CATEGORY),
            Some(CIRCLE_COLLIDER_2D_KIND)
        );
    }

    #[test]
    fn generated_probe_exposes_particle_renderer_facade() {
        let mut world = World::new();
        world.register_component::<acacia_vfx::emitter::ParticleEmitter>("ParticleEmitter");

        let entity = world.spawn();
        world.add_component(entity, acacia_vfx::emitter::ParticleEmitter::default());

        assert_eq!(
            managed_component_exists(&world, entity, PARTICLE_EMITTER_KIND),
            Some(true)
        );
        assert_eq!(
            managed_component_exists(&world, entity, PARTICLE_SYSTEM_RENDERER_3D_KIND),
            Some(true)
        );
        assert_eq!(
            managed_component_count(&world, entity, RENDERER_3D_CATEGORY),
            Some(1)
        );
        assert_eq!(
            managed_component_first(&world, entity, RENDERER_3D_CATEGORY),
            Some(PARTICLE_SYSTEM_RENDERER_3D_KIND)
        );
    }
}

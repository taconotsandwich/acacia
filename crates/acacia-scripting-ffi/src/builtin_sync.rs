//! Builtin sync blob: the fixed-layout section appended to every script's field
//! blob so that C# can read/write Transform, Camera, and Rigidbody without
//! going through individual FFI calls each frame.

/// Dirty bits: bit 0 = transform, bit 1 = camera, bit 2 = rigidbody.
pub const DIRTY_TRANSFORM: u32 = 1 << 0;
pub const DIRTY_CAMERA: u32 = 1 << 1;
pub const DIRTY_RIGIDBODY: u32 = 1 << 2;

/// Has bits: which components the entity actually has.
pub const HAS_TRANSFORM: u32 = 1 << 0;
pub const HAS_CAMERA: u32 = 1 << 1;
pub const HAS_RIGIDBODY: u32 = 1 << 2;

/// Flat transform data: position (3) + rotation (4) + scale (3) = 10 floats = 40 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SyncTransform {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

/// Flat camera data = 28 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SyncCamera {
    pub fov: f32,
    pub aspect: f32,
    pub orthographic_size: f32,
    pub near: f32,
    pub far: f32,
    pub priority: i32,
    pub enabled: u8,
    pub projection_type: u8,
    pub _pad: [u8; 2],
}

/// Flat rigidbody data = 28 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SyncRigidbody {
    pub gravity_scale: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub mass_override: f32,
    pub freeze_rotation: [u8; 3],
    pub freeze_position: [u8; 3],
    pub body_type: u8,
    pub ccd_enabled: u8,
    pub has_mass_override: u8,
    pub _pad: [u8; 3],
}

/// Composite blob: dirty_bits + has_bits + transform + camera + rigidbody.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BuiltinSyncBlob {
    pub dirty_bits: u32,
    pub has_bits: u32,
    pub transform: SyncTransform,
    pub camera: SyncCamera,
    pub rigidbody: SyncRigidbody,
}

/// Total byte size of the builtin sync section.
pub const BUILTIN_SYNC_SIZE: usize = std::mem::size_of::<BuiltinSyncBlob>();
/// Required byte alignment of the builtin sync section.
pub const BUILTIN_SYNC_ALIGN: usize = std::mem::align_of::<BuiltinSyncBlob>();

const PROJECTION_PERSPECTIVE: u8 = 0;
const PROJECTION_ORTHOGRAPHIC: u8 = 1;
const DEFAULT_PERSPECTIVE_FOV: f32 = std::f32::consts::FRAC_PI_3;

/// Copy ECS component data into the builtin sync section of a field blob.
/// `builtin_ptr` points to the START of the builtin section (not the start of the full blob).
///
/// # Safety
///
/// `builtin_ptr` must point to a writeable region of at least `BUILTIN_SYNC_SIZE` bytes,
/// properly aligned for `BuiltinSyncBlob`.
pub unsafe fn write_ecs_to_builtin(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    builtin_ptr: *mut u8,
) {
    let blob = &mut *(builtin_ptr as *mut BuiltinSyncBlob);

    blob.dirty_bits = 0;
    let mut has = 0u32;

    // --- Transform ---
    if let Some(lt) = world.get_component::<acacia_ecs::transform::LocalTransform>(entity) {
        has |= HAS_TRANSFORM;
        blob.transform.position = [lt.position.x, lt.position.y, lt.position.z];
        blob.transform.rotation = [lt.rotation.x, lt.rotation.y, lt.rotation.z, lt.rotation.w];
        blob.transform.scale = [lt.scale.x, lt.scale.y, lt.scale.z];
    }

    // --- Camera ---
    if let Some(cam) = world.get_component::<acacia_render::Camera>(entity) {
        has |= HAS_CAMERA;
        match cam.projection {
            acacia_render::Projection::Perspective {
                fov_y,
                aspect,
                near,
                far,
            } => {
                blob.camera.fov = fov_y;
                blob.camera.aspect = aspect;
                blob.camera.orthographic_size = 20.0;
                blob.camera.near = near;
                blob.camera.far = far;
                blob.camera.projection_type = PROJECTION_PERSPECTIVE;
            }
            acacia_render::Projection::Orthographic {
                left,
                right,
                bottom,
                top,
                near,
                far,
            } => {
                let height = (top - bottom).abs().max(1e-6);
                blob.camera.fov = DEFAULT_PERSPECTIVE_FOV;
                blob.camera.aspect = ((right - left).abs() / height).max(1e-6);
                blob.camera.orthographic_size = height;
                blob.camera.near = near;
                blob.camera.far = far;
                blob.camera.projection_type = PROJECTION_ORTHOGRAPHIC;
            }
        }
        blob.camera.priority = cam.priority;
        blob.camera.enabled = if cam.enabled { 1 } else { 0 };
        blob.camera._pad = [0; 2];
    }

    // --- Rigidbody ---
    if let Some(rb) = world.get_component::<acacia_physics::Rigidbody>(entity) {
        has |= HAS_RIGIDBODY;
        blob.rigidbody.gravity_scale = rb.gravity_scale;
        blob.rigidbody.linear_damping = rb.linear_damping;
        blob.rigidbody.angular_damping = rb.angular_damping;
        let (has_mass, mass_val) = match rb.mass_override {
            Some(m) => (1u8, m),
            None => (0u8, 0.0),
        };
        blob.rigidbody.mass_override = mass_val;
        blob.rigidbody.has_mass_override = has_mass;
        blob.rigidbody.freeze_rotation = [
            rb.freeze_rotation.x as u8,
            rb.freeze_rotation.y as u8,
            rb.freeze_rotation.z as u8,
        ];
        blob.rigidbody.freeze_position = [
            rb.freeze_position.x as u8,
            rb.freeze_position.y as u8,
            rb.freeze_position.z as u8,
        ];
        blob.rigidbody.body_type = match rb.body_type {
            acacia_physics::BodyType::Dynamic => 0,
            acacia_physics::BodyType::Kinematic => 1,
            acacia_physics::BodyType::Static => 2,
        };
        blob.rigidbody.ccd_enabled = rb.ccd_enabled as u8;
        blob.rigidbody._pad = [0; 3];
    }

    blob.has_bits = has;
}

/// Read dirty bits from the builtin sync section and copy modified data back to ECS.
/// `builtin_ptr` points to the START of the builtin section.
///
/// # Safety
///
/// `builtin_ptr` must point to a readable region of at least `BUILTIN_SYNC_SIZE` bytes,
/// properly aligned for `BuiltinSyncBlob`.
pub unsafe fn read_builtin_to_ecs(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    builtin_ptr: *const u8,
) {
    let blob = &*(builtin_ptr as *const BuiltinSyncBlob);
    let dirty = blob.dirty_bits;

    // --- Transform ---
    if dirty & DIRTY_TRANSFORM != 0 {
        if let Some(lt) = world.get_component_mut::<acacia_ecs::transform::LocalTransform>(entity) {
            let p = &blob.transform.position;
            let r = &blob.transform.rotation;
            let s = &blob.transform.scale;
            lt.position = glam::Vec3::new(p[0], p[1], p[2]);
            lt.rotation = glam::Quat::from_xyzw(r[0], r[1], r[2], r[3]);
            lt.scale = glam::Vec3::new(s[0], s[1], s[2]);
        }
    }

    // --- Camera ---
    if dirty & DIRTY_CAMERA != 0 {
        if let Some(cam) = world.get_component_mut::<acacia_render::Camera>(entity) {
            let sc = &blob.camera;
            let aspect = if sc.aspect.is_finite() && sc.aspect > 1e-6 {
                sc.aspect
            } else {
                16.0 / 9.0
            };
            let projection = if sc.projection_type == PROJECTION_ORTHOGRAPHIC {
                let height = if sc.orthographic_size.is_finite() && sc.orthographic_size > 1e-6 {
                    sc.orthographic_size
                } else {
                    20.0
                };
                let width = height * aspect;
                acacia_render::Projection::Orthographic {
                    left: -width * 0.5,
                    right: width * 0.5,
                    bottom: -height * 0.5,
                    top: height * 0.5,
                    near: sc.near,
                    far: sc.far,
                }
            } else {
                let fov_y = if sc.fov > 1e-6 {
                    sc.fov
                } else {
                    DEFAULT_PERSPECTIVE_FOV
                };
                acacia_render::Projection::Perspective {
                    fov_y,
                    aspect,
                    near: sc.near,
                    far: sc.far,
                }
            };
            cam.projection = projection;
            cam.priority = sc.priority;
            cam.enabled = sc.enabled != 0;
        }
    }

    // --- Rigidbody ---
    if dirty & DIRTY_RIGIDBODY != 0 {
        if let Some(rb) = world.get_component_mut::<acacia_physics::Rigidbody>(entity) {
            let sr = &blob.rigidbody;
            rb.gravity_scale = sr.gravity_scale;
            rb.linear_damping = sr.linear_damping;
            rb.angular_damping = sr.angular_damping;
            rb.mass_override = if sr.has_mass_override != 0 {
                Some(sr.mass_override)
            } else {
                None
            };
            rb.freeze_rotation = glam::BVec3::new(
                sr.freeze_rotation[0] != 0,
                sr.freeze_rotation[1] != 0,
                sr.freeze_rotation[2] != 0,
            );
            rb.freeze_position = glam::BVec3::new(
                sr.freeze_position[0] != 0,
                sr.freeze_position[1] != 0,
                sr.freeze_position[2] != 0,
            );
            rb.body_type = match sr.body_type {
                1 => acacia_physics::BodyType::Kinematic,
                2 => acacia_physics::BodyType::Static,
                _ => acacia_physics::BodyType::Dynamic,
            };
            rb.ccd_enabled = sr.ccd_enabled != 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::world::World;

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<acacia_ecs::transform::LocalTransform>("LocalTransform");
        world.register_component::<acacia_render::Camera>("Camera");
        world.register_component::<acacia_physics::Rigidbody>("Rigidbody");
        world
    }

    #[test]
    fn test_builtin_sync_size() {
        assert_eq!(BUILTIN_SYNC_SIZE, 104);
    }

    #[test]
    fn test_sub_struct_sizes() {
        assert_eq!(std::mem::size_of::<SyncTransform>(), 40);
        assert_eq!(std::mem::size_of::<SyncCamera>(), 28);
        assert_eq!(std::mem::size_of::<SyncRigidbody>(), 28);
    }

    #[test]
    fn test_write_read_transform_roundtrip() {
        let mut world = setup_world();
        let entity = world.spawn();
        let original = acacia_ecs::transform::LocalTransform {
            position: glam::Vec3::new(1.0, 2.0, 3.0),
            rotation: glam::Quat::from_xyzw(0.0, 0.707, 0.0, 0.707),
            scale: glam::Vec3::new(0.5, 1.5, 2.5),
        };
        world.add_component(entity, original);

        let mut buf = [0u8; BUILTIN_SYNC_SIZE];
        let ptr = buf.as_mut_ptr();

        // Write ECS -> blob
        unsafe { write_ecs_to_builtin(&world, entity, ptr) };

        let blob = unsafe { &*(ptr as *const BuiltinSyncBlob) };
        assert_eq!(blob.has_bits & HAS_TRANSFORM, HAS_TRANSFORM);
        assert_eq!(blob.dirty_bits, 0);

        // Modify the blob and set dirty
        let blob_mut = unsafe { &mut *(ptr as *mut BuiltinSyncBlob) };
        blob_mut.transform.position = [10.0, 20.0, 30.0];
        blob_mut.dirty_bits = DIRTY_TRANSFORM;

        // Read blob -> ECS
        unsafe { read_builtin_to_ecs(&mut world, entity, ptr) };

        let lt = world
            .get_component::<acacia_ecs::transform::LocalTransform>(entity)
            .unwrap();
        assert_eq!(lt.position.x, 10.0);
        assert_eq!(lt.position.y, 20.0);
        assert_eq!(lt.position.z, 30.0);
        // rotation and scale should be unchanged from what was written to blob
        assert!((lt.rotation.y - 0.707).abs() < 1e-5);
        assert_eq!(lt.scale.x, 0.5);
    }

    #[test]
    fn test_write_read_camera_roundtrip() {
        let mut world = setup_world();
        let entity = world.spawn();
        let cam = acacia_render::Camera {
            projection: acacia_render::Projection::Perspective {
                fov_y: 1.047,
                aspect: 16.0 / 9.0,
                near: 0.1,
                far: 1000.0,
            },
            priority: 5,
            enabled: true,
            ..Default::default()
        };
        world.add_component(entity, cam);

        let mut buf = [0u8; BUILTIN_SYNC_SIZE];
        let ptr = buf.as_mut_ptr();

        unsafe { write_ecs_to_builtin(&world, entity, ptr) };

        let blob = unsafe { &*(ptr as *const BuiltinSyncBlob) };
        assert_eq!(blob.has_bits & HAS_CAMERA, HAS_CAMERA);
        assert_eq!(blob.camera.fov, 1.047);
        assert_eq!(blob.camera.aspect, 16.0 / 9.0);
        assert_eq!(blob.camera.orthographic_size, 20.0);
        assert_eq!(blob.camera.near, 0.1);
        assert_eq!(blob.camera.far, 1000.0);
        assert_eq!(blob.camera.priority, 5);
        assert_eq!(blob.camera.enabled, 1);
        assert_eq!(blob.camera.projection_type, PROJECTION_PERSPECTIVE);

        // Modify and write back
        let blob_mut = unsafe { &mut *(ptr as *mut BuiltinSyncBlob) };
        blob_mut.camera.fov = 0.785;
        blob_mut.camera.aspect = 4.0 / 3.0;
        blob_mut.camera.priority = 10;
        blob_mut.camera.enabled = 0;
        blob_mut.dirty_bits = DIRTY_CAMERA;

        unsafe { read_builtin_to_ecs(&mut world, entity, ptr) };

        let c = world
            .get_component::<acacia_render::Camera>(entity)
            .unwrap();
        assert_eq!(c.priority, 10);
        assert!(!c.enabled);
        match c.projection {
            acacia_render::Projection::Perspective { fov_y, aspect, .. } => {
                assert!((fov_y - 0.785).abs() < 1e-5);
                assert!((aspect - 4.0 / 3.0).abs() < 1e-5);
            }
            _ => panic!("expected Perspective projection"),
        }
    }

    #[test]
    fn test_write_read_rigidbody_roundtrip() {
        let mut world = setup_world();
        let entity = world.spawn();
        let rb = acacia_physics::Rigidbody {
            body_type: acacia_physics::BodyType::Kinematic,
            gravity_scale: 2.0,
            linear_damping: 0.5,
            angular_damping: 0.1,
            freeze_rotation: glam::BVec3::new(true, false, true),
            freeze_position: glam::BVec3::FALSE,
            ccd_enabled: true,
            mass_override: Some(10.0),
        };
        world.add_component(entity, rb);

        let mut buf = [0u8; BUILTIN_SYNC_SIZE];
        let ptr = buf.as_mut_ptr();

        unsafe { write_ecs_to_builtin(&world, entity, ptr) };

        let blob = unsafe { &*(ptr as *const BuiltinSyncBlob) };
        assert_eq!(blob.has_bits & HAS_RIGIDBODY, HAS_RIGIDBODY);
        assert_eq!(blob.rigidbody.gravity_scale, 2.0);
        assert_eq!(blob.rigidbody.linear_damping, 0.5);
        assert_eq!(blob.rigidbody.angular_damping, 0.1);
        assert_eq!(blob.rigidbody.mass_override, 10.0);
        assert_eq!(blob.rigidbody.has_mass_override, 1);
        assert_eq!(blob.rigidbody.body_type, 1); // Kinematic
        assert_eq!(blob.rigidbody.ccd_enabled, 1);
        assert_eq!(blob.rigidbody.freeze_rotation, [1, 0, 1]);
        assert_eq!(blob.rigidbody.freeze_position, [0, 0, 0]);

        // Modify and write back
        let blob_mut = unsafe { &mut *(ptr as *mut BuiltinSyncBlob) };
        blob_mut.rigidbody.gravity_scale = 0.5;
        blob_mut.rigidbody.body_type = 0; // Dynamic
        blob_mut.rigidbody.has_mass_override = 0;
        blob_mut.dirty_bits = DIRTY_RIGIDBODY;

        unsafe { read_builtin_to_ecs(&mut world, entity, ptr) };

        let r = world
            .get_component::<acacia_physics::Rigidbody>(entity)
            .unwrap();
        assert_eq!(r.gravity_scale, 0.5);
        assert_eq!(r.body_type, acacia_physics::BodyType::Dynamic);
        assert!(r.mass_override.is_none());
    }

    #[test]
    fn test_dirty_bits_respected() {
        let mut world = setup_world();
        let entity = world.spawn();
        let original_pos = glam::Vec3::new(1.0, 2.0, 3.0);
        world.add_component(
            entity,
            acacia_ecs::transform::LocalTransform {
                position: original_pos,
                rotation: glam::Quat::IDENTITY,
                scale: glam::Vec3::ONE,
            },
        );
        world.add_component(entity, acacia_render::Camera::default());

        let mut buf = [0u8; BUILTIN_SYNC_SIZE];
        let ptr = buf.as_mut_ptr();

        unsafe { write_ecs_to_builtin(&world, entity, ptr) };

        // Modify both transform and camera in blob, but only mark camera dirty
        let blob_mut = unsafe { &mut *(ptr as *mut BuiltinSyncBlob) };
        blob_mut.transform.position = [99.0, 99.0, 99.0];
        blob_mut.camera.priority = 42;
        blob_mut.dirty_bits = DIRTY_CAMERA; // only camera is dirty

        unsafe { read_builtin_to_ecs(&mut world, entity, ptr) };

        // Transform should NOT have been updated
        let lt = world
            .get_component::<acacia_ecs::transform::LocalTransform>(entity)
            .unwrap();
        assert_eq!(lt.position.x, 1.0);
        assert_eq!(lt.position.y, 2.0);
        assert_eq!(lt.position.z, 3.0);

        // Camera SHOULD have been updated
        let cam = world
            .get_component::<acacia_render::Camera>(entity)
            .unwrap();
        assert_eq!(cam.priority, 42);
    }

    #[test]
    fn test_missing_component_not_copied() {
        let mut world = setup_world();
        let entity = world.spawn();
        // Entity has no components at all

        let mut buf = [0u8; BUILTIN_SYNC_SIZE];
        let ptr = buf.as_mut_ptr();

        // Write should succeed, has_bits should be 0
        unsafe { write_ecs_to_builtin(&world, entity, ptr) };

        let blob = unsafe { &*(ptr as *const BuiltinSyncBlob) };
        assert_eq!(blob.has_bits, 0);
        assert_eq!(blob.dirty_bits, 0);

        // Mark everything dirty and try to read back -- should be a no-op
        let blob_mut = unsafe { &mut *(ptr as *mut BuiltinSyncBlob) };
        blob_mut.dirty_bits = DIRTY_TRANSFORM | DIRTY_CAMERA | DIRTY_RIGIDBODY;
        blob_mut.transform.position = [99.0, 99.0, 99.0];

        // This should not panic or corrupt anything
        unsafe { read_builtin_to_ecs(&mut world, entity, ptr) };

        // Entity still has no components
        assert!(world
            .get_component::<acacia_ecs::transform::LocalTransform>(entity)
            .is_none());
        assert!(world
            .get_component::<acacia_render::Camera>(entity)
            .is_none());
        assert!(world
            .get_component::<acacia_physics::Rigidbody>(entity)
            .is_none());
    }
}

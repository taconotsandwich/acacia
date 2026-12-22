use super::*;

#[test]
fn entity_round_trip() {
    let entity = Entity::new(42, 7);
    let ffi: FfiEntity = entity.into();
    let back: Entity = ffi.into();
    assert_eq!(back.index(), 42);
    assert_eq!(back.generation(), 7);
}

#[test]
fn entity_max_values() {
    let entity = Entity::new(u32::MAX, u32::MAX);
    let ffi: FfiEntity = entity.into();
    let back: Entity = ffi.into();
    assert_eq!(back.index(), u32::MAX);
    assert_eq!(back.generation(), u32::MAX);
}

#[test]
fn vec3_round_trip() {
    let v = Vec3::new(1.0, -2.5, 7.77);
    let ffi: FfiVec3 = v.into();
    let back: Vec3 = ffi.into();
    assert_eq!(v, back);
}

#[test]
fn quat_round_trip() {
    let q = Quat::from_xyzw(0.1, 0.2, 0.3, 0.9);
    let ffi: FfiQuat = q.into();
    let back: Quat = ffi.into();
    assert_eq!(q.x, back.x);
    assert_eq!(q.y, back.y);
    assert_eq!(q.z, back.z);
    assert_eq!(q.w, back.w);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn transform_round_trip() {
    let t = acacia_ecs::transform3d::Transform3D::identity()
        .with_local_position(Vec3::new(1.0, 2.0, 3.0))
        .with_local_rotation(Quat::from_xyzw(0.0, 0.0, 0.0, 1.0))
        .with_local_scale(Vec3::new(1.0, 1.0, 1.0));
    let ffi: FfiTransform3D = t.into();
    let back: acacia_ecs::transform3d::Transform3D = ffi.into();
    assert_eq!(t.local_position(), back.local_position());
    assert_eq!(t.local_scale(), back.local_scale());
}

#[test]
fn component_type_id_round_trip() {
    let id = ComponentTypeId::from_raw_unchecked(42);
    let ffi: FfiComponentTypeId = id.into();
    let back: ComponentTypeId = ffi.into();
    assert_eq!(id, back);
}

#[test]
fn script_type_id_round_trip() {
    let id = ScriptTypeId::from_raw_unchecked(999);
    let ffi: FfiScriptTypeId = id.into();
    let back: ScriptTypeId = ffi.into();
    assert_eq!(id, back);
}

#[test]
fn gc_handle_round_trip() {
    let h = GCHandle(0xDEAD_BEEF);
    let ffi: FfiGCHandle = h.into();
    let back: GCHandle = ffi.into();
    assert_eq!(h, back);
}

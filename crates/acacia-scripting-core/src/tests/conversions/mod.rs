use acacia_core::engine::EntityBits;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, Quaternion, Vector3};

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
    let v = Vector3::new(1.0, -2.5, 7.77);
    let ffi: FfiVec3 = v.into();
    let back: Vector3 = ffi.into();
    assert_eq!(v, back);
}

#[test]
fn quat_round_trip() {
    let q = Quaternion::new(0.1, 0.2, 0.3, 0.9);
    let ffi: FfiQuat = q.into();
    let back: Quaternion = ffi.into();
    assert_eq!(q.x, back.x);
    assert_eq!(q.y, back.y);
    assert_eq!(q.z, back.z);
    assert_eq!(q.w, back.w);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn transform_round_trip() {
    let t = acacia_ecs::transform3d::Transform3D::identity()
        .with_local_position(Vector3::new(1.0, 2.0, 3.0))
        .with_local_rotation(Quaternion::new(0.0, 0.0, 0.0, 1.0))
        .with_local_scale(Vector3::new(1.0, 1.0, 1.0));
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

fn ffi_texture(kind: u8, handle: u64, asset_id: [u8; 16]) -> FfiTextureRef {
    FfiTextureRef {
        kind,
        _pad: [0; 7],
        handle,
        asset_id,
    }
}

#[test]
fn every_texture_ref_form_round_trips_through_its_ffi_bytes() {
    let id = AssetId::from_stable_name("tests/scripting-core/texture-ref");
    for parts in [
        TextureRefParts::Nil,
        TextureRefParts::Texture(id),
        TextureRefParts::RenderTexture(id),
        TextureRefParts::RuntimeTexture(0x0000_0003_0000_0001),
        TextureRefParts::RuntimeRenderTexture(0x0000_0004_0000_0002),
    ] {
        let texture = texture_ref_from_parts(parts);
        let ffi = FfiTextureRef::from(texture);
        assert_eq!(texture_ref("texture", Some(&ffi)), Ok(texture), "{parts:?}");
    }
}

#[test]
fn texture_ref_bytes_carry_the_csharp_kind_values() {
    let id = AssetId::from_stable_name("tests/scripting-core/texture-ref-bytes");
    let cases = [
        (TextureRefParts::Nil, ffi_texture(0, 0, [0; 16])),
        (TextureRefParts::Texture(id), ffi_texture(1, 0, *asset_id_as_bytes(&id))),
        (
            TextureRefParts::RenderTexture(id),
            ffi_texture(2, 0, *asset_id_as_bytes(&id)),
        ),
        (
            TextureRefParts::RuntimeTexture(9 << 32),
            ffi_texture(3, 9 << 32, [0; 16]),
        ),
        (
            TextureRefParts::RuntimeRenderTexture(9 << 32),
            ffi_texture(4, 9 << 32, [0; 16]),
        ),
    ];
    for (parts, ffi) in cases {
        assert_eq!(FfiTextureRef::from(texture_ref_from_parts(parts)), ffi, "{parts:?}");
    }
    assert_eq!(core::mem::size_of::<FfiTextureRef>(), 32);
}

#[test]
fn texture_ref_bytes_a_script_never_makes_are_refused() {
    let id = *asset_id_as_bytes(&AssetId::from_stable_name("tests/scripting-core/texture-ref-refused"));
    let refused = [
        (ffi_texture(5, 0, [0; 16]), "5 is not a texture kind"),
        (ffi_texture(255, 1, id), "255 is not a texture kind"),
        (ffi_texture(1, 7, id), "a texture asset carries no handle"),
        (ffi_texture(2, 7, id), "a texture asset carries no handle"),
        (ffi_texture(1, 0, [0; 16]), "a texture asset needs a non-nil id"),
        (ffi_texture(2, 0, [0; 16]), "a texture asset needs a non-nil id"),
        (
            ffi_texture(3, 0, [0; 16]),
            "a runtime or render texture needs a non-zero handle",
        ),
        (
            ffi_texture(4, 0, [0; 16]),
            "a runtime or render texture needs a non-zero handle",
        ),
        (ffi_texture(3, 7, id), "a runtime or render texture carries no asset id"),
        (ffi_texture(4, 7, id), "a runtime or render texture carries no asset id"),
        (ffi_texture(0, 7, [0; 16]), "an empty texture carries no handle or id"),
        (ffi_texture(0, 0, id), "an empty texture carries no handle or id"),
    ];
    for (ffi, reason) in refused {
        assert_eq!(
            texture_ref("texture", Some(&ffi)),
            Err(StatusCode::InvalidArgument),
            "{ffi:?}"
        );
        assert_eq!(crate::error_buffer::peek_last_error(), format!("texture: {reason}"));
    }
    assert_eq!(texture_ref("texture", None), Err(StatusCode::InvalidArgument));
}

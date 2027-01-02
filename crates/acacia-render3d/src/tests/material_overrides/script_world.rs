//! The `MaterialOverrides` calls of a Rust script, through a script context:
//! each reads the renderer and the layouts, and writes the set.

use acacia_core::{AssetId, Color, Entity, TextureRef, Vector2, Vector3, Vector4};
use acacia_script_host::test_harness::ScriptHarness;

use super::*;

/// The layout every uniform kind and a texture can be set against.
fn every_kind() -> MaterialBindingLayout {
    MaterialBindingLayout::from_rows(
        PROJECT_MATERIAL_BINDING_DOMAIN,
        &[
            ("f", MaterialPropertyKind::Float),
            ("v2", MaterialPropertyKind::Vec2),
            ("v3", MaterialPropertyKind::Vec3),
            ("v4", MaterialPropertyKind::Vec4),
            ("c", MaterialPropertyKind::Color),
            ("i", MaterialPropertyKind::Int),
            ("u", MaterialPropertyKind::UInt),
            ("b", MaterialPropertyKind::Bool),
            ("t", MaterialPropertyKind::Texture),
        ],
    )
}

/// A harness with a mesh renderer whose material has `every_kind`, when
/// `loaded`, and a bare node.
fn harness(loaded: bool) -> (ScriptHarness, Entity, Entity) {
    let mut harness = ScriptHarness::new();
    let material = MaterialId(AssetId::new());
    let renderer = harness.spawn();
    let bare = harness.spawn();
    harness.add_component(renderer, MeshRenderer::default().with_material(material.into()));
    harness.add_component(renderer, MaterialOverrides::default());
    let mut layouts = MaterialBindingLayouts::new();
    if loaded {
        layouts.publish(material, every_kind(), |_, _| [0; 4]);
    }
    harness.insert_resource(layouts);
    (harness, renderer, bare)
}

#[test]
fn every_kind_reads_back_what_was_set() {
    let (mut harness, renderer, _) = harness(true);
    let foam = texture();
    let read = harness.ctx(renderer, |ctx| {
        MaterialOverrides::set_float(ctx, renderer, key("f"), 0.5).unwrap();
        MaterialOverrides::set_vector2(ctx, renderer, key("v2"), Vector2::new(1.0, 2.0)).unwrap();
        MaterialOverrides::set_vector3(ctx, renderer, key("v3"), Vector3::new(1.0, 2.0, 3.0)).unwrap();
        MaterialOverrides::set_vector4(ctx, renderer, key("v4"), Vector4::new(1.0, 2.0, 3.0, 4.0)).unwrap();
        MaterialOverrides::set_color(ctx, renderer, key("c"), Color::new(0.1, 0.2, 0.3, 0.4)).unwrap();
        MaterialOverrides::set_int(ctx, renderer, key("i"), -7).unwrap();
        MaterialOverrides::set_uint(ctx, renderer, key("u"), 7).unwrap();
        MaterialOverrides::set_bool(ctx, renderer, key("b"), true).unwrap();
        MaterialOverrides::set_texture(ctx, renderer, key("t"), foam).unwrap();
        (
            MaterialOverrides::get_float(ctx, renderer, key("f")),
            MaterialOverrides::get_vector2(ctx, renderer, key("v2")),
            MaterialOverrides::get_vector3(ctx, renderer, key("v3")),
            MaterialOverrides::get_vector4(ctx, renderer, key("v4")),
            MaterialOverrides::get_color(ctx, renderer, key("c")),
            MaterialOverrides::get_int(ctx, renderer, key("i")),
            MaterialOverrides::get_uint(ctx, renderer, key("u")),
            MaterialOverrides::get_bool(ctx, renderer, key("b")),
            MaterialOverrides::get_texture(ctx, renderer, key("t")),
        )
    });
    assert_eq!(
        read,
        (
            Ok(Some(0.5)),
            Ok(Some(Vector2::new(1.0, 2.0))),
            Ok(Some(Vector3::new(1.0, 2.0, 3.0))),
            Ok(Some(Vector4::new(1.0, 2.0, 3.0, 4.0))),
            Ok(Some(Color::new(0.1, 0.2, 0.3, 0.4))),
            Ok(Some(-7)),
            Ok(Some(7)),
            Ok(Some(true)),
            Ok(Some(foam)),
        )
    );
}

#[test]
fn an_unset_key_reads_none_and_clearing_returns_to_the_material() {
    let (mut harness, renderer, _) = harness(true);
    let read = harness.ctx(renderer, |ctx| {
        let unset = MaterialOverrides::get_bool(ctx, renderer, key("b"));
        MaterialOverrides::set_float(ctx, renderer, key("f"), 0.5).unwrap();
        MaterialOverrides::set_int(ctx, renderer, key("i"), 3).unwrap();
        MaterialOverrides::clear(ctx, renderer, key("f")).unwrap();
        MaterialOverrides::clear(ctx, renderer, key("f")).unwrap();
        let after_clear = (
            MaterialOverrides::get_float(ctx, renderer, key("f")),
            MaterialOverrides::get_int(ctx, renderer, key("i")),
        );
        MaterialOverrides::clear_all(ctx, renderer).unwrap();
        (unset, after_clear, MaterialOverrides::get_int(ctx, renderer, key("i")))
    });
    assert_eq!(read, (Ok(None), (Ok(None), Ok(Some(3))), Ok(None)));
}

#[test]
fn calls_on_a_node_without_a_renderer_fail() {
    let (mut harness, _, bare) = harness(true);
    let read = harness.ctx(bare, |ctx| {
        (
            MaterialOverrides::set_float(ctx, bare, key("f"), 1.0),
            MaterialOverrides::get_float(ctx, bare, key("f")),
            MaterialOverrides::clear(ctx, bare, key("f")),
            MaterialOverrides::clear_all(ctx, bare),
        )
    });
    let missing = MaterialOverrideError::MissingRenderer;
    assert_eq!(read, (Err(missing), Err(missing), Err(missing), Err(missing)));
}

#[test]
fn a_loaded_material_refuses_unknown_keys_and_other_kinds() {
    let (mut harness, renderer, _) = harness(true);
    let read = harness.ctx(renderer, |ctx| {
        (
            MaterialOverrides::set_float(ctx, renderer, key("nope"), 1.0),
            MaterialOverrides::set_float(ctx, renderer, key("c"), 1.0),
            MaterialOverrides::get_vector2(ctx, renderer, key("v3")),
            MaterialOverrides::set_texture(ctx, renderer, key("t"), TextureRef::nil()),
            MaterialOverrides::set_vector3(ctx, renderer, key("v3"), Vector3::new(0.0, f32::NAN, 0.0)),
        )
    });
    assert_eq!(
        read,
        (
            Err(MaterialOverrideError::UnknownProperty { key: key("nope") }),
            Err(MaterialOverrideError::PropertyKindMismatch { key: key("c") }),
            Err(MaterialOverrideError::PropertyKindMismatch { key: key("v3") }),
            Err(MaterialOverrideError::NilTexture { key: key("t") }),
            Err(MaterialOverrideError::NotFinite { key: key("v3") }),
        )
    );
}

#[test]
fn a_material_that_has_not_loaded_holds_any_write() {
    let (mut harness, renderer, _) = harness(false);
    let read = harness.ctx(renderer, |ctx| {
        MaterialOverrides::set_float(ctx, renderer, key("nope"), 1.0).unwrap();
        MaterialOverrides::get_float(ctx, renderer, key("nope"))
    });
    assert_eq!(read, Ok(Some(1.0)));
}

#[test]
fn a_world_without_layouts_reports_them_missing() {
    let mut harness = ScriptHarness::new();
    let renderer = harness.spawn();
    harness.add_component(renderer, BillboardRenderer::default());
    harness.add_component(renderer, MaterialOverrides::default());
    let read = harness.ctx(renderer, |ctx| {
        (
            MaterialOverrides::set_float(ctx, renderer, key("f"), 1.0),
            MaterialOverrides::get_float(ctx, renderer, key("f")),
            MaterialOverrides::clear_all(ctx, renderer),
        )
    });
    assert_eq!(
        read,
        (
            Err(MaterialOverrideError::MissingMaterialLayouts),
            Err(MaterialOverrideError::MissingMaterialLayouts),
            Ok(())
        )
    );
}

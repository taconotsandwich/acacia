use acacia_core::{AssetId, TextureRef};
use acacia_ecs::World;
use acacia_render::material::{MaterialBindingLayout, PROJECT_MATERIAL_BINDING_DOMAIN};

use super::material_property_keys::{
    BUILTIN_MATERIAL_LAYOUTS, lit_material_keys, pbr_material_keys, stylized_material_keys, unlit_material_keys,
};
use super::*;
use crate::components::{BillboardRenderer, MaterialId, MeshRenderer};
use crate::decal::Decal;
use crate::engine::{
    MAX_MATERIAL_OVERRIDES, MaterialBindingLayouts, MaterialOverrideValue, MaterialOverridesState, PropertyCheck,
    apply_clear, apply_clear_all, apply_set, bind_material_overrides, check_set_texture, check_set_uniform,
    install_material_overrides, material_property_key_bits, material_property_key_from_bits, override_value,
    property_check, renderer_material, reserve_entries,
};

mod bind;
#[cfg(feature = "native-scripts")]
mod script_world;

fn key(name: &str) -> MaterialPropertyKey {
    MaterialPropertyKey::new(name)
}

fn words(values: &[f32]) -> [u32; 4] {
    let mut words = [0; 4];
    for (word, value) in words.iter_mut().zip(values) {
        *word = value.to_bits();
    }
    words
}

fn texture() -> TextureRef {
    acacia_core::engine::texture_ref_from_parts(acacia_core::engine::TextureRefParts::Texture(AssetId::new()))
}

/// A layout of two uniforms and a texture, under the project domain.
fn project_layout() -> MaterialBindingLayout {
    MaterialBindingLayout::from_rows(
        PROJECT_MATERIAL_BINDING_DOMAIN,
        &[
            ("tint", MaterialPropertyKind::Color),
            ("glow", MaterialPropertyKind::Float),
            ("foam", MaterialPropertyKind::Texture),
        ],
    )
}

fn published(material: MaterialId) -> MaterialBindingLayouts {
    let mut layouts = MaterialBindingLayouts::new();
    layouts.publish(material, project_layout(), |key, _| {
        if key == MaterialPropertyKey::new("glow") {
            words(&[0.25])
        } else {
            words(&[0.5, 0.5, 0.5, 1.0])
        }
    });
    layouts
}

fn checked(signature: Option<u64>, material: MaterialId) -> PropertyCheck {
    let layouts = match signature {
        Some(_) => published(material),
        None => MaterialBindingLayouts::new(),
    };
    property_check(&layouts, material, key("glow"), MaterialPropertyKind::Float).unwrap()
}

/// What a write learns before the material's layout is known.
fn pending() -> PropertyCheck {
    checked(None, MaterialId(AssetId::new()))
}

fn set(overrides: &mut MaterialOverrides, property: PropertyCheck, name: &str, value: f32) {
    let write = check_set_uniform(
        overrides,
        property,
        key(name),
        MaterialPropertyKind::Float,
        words(&[value]),
    )
    .unwrap();
    apply_set(overrides, write);
}

#[test]
fn generated_keys_are_the_hash_of_their_names() {
    assert_eq!(pbr_material_keys::METALLIC, key("metallic"));
    assert_eq!(pbr_material_keys::ANISOTROPY_TEXTURE, key("anisotropy_texture"));
    assert_eq!(unlit_material_keys::ALBEDO_TEXTURE, key("albedo_texture"));
    assert_eq!(lit_material_keys::SHININESS, key("shininess"));
    assert_eq!(
        stylized_material_keys::OUTLINE_MASK_TEXTURE,
        key("outline_mask_texture")
    );
    assert_eq!(
        material_property_key_bits(key("tint")),
        acacia_render::material::material_property_key("tint")
    );
    assert_eq!(
        material_property_key_from_bits(material_property_key_bits(key("tint"))),
        key("tint")
    );
}

#[test]
fn builtin_layouts_bind_every_generated_row_under_their_own_domain() {
    let layouts = MaterialBindingLayouts::new();
    assert_eq!(layouts.layout_count(), 4);
    for (kind, domain, rows) in BUILTIN_MATERIAL_LAYOUTS {
        let layout = layouts.builtin_layout(*kind);
        assert_eq!(*layout, MaterialBindingLayout::from_rows(domain, rows));
        for (name, row_kind) in *rows {
            assert_eq!(layout.property(key(name).bits()), Ok(*row_kind), "{kind:?} {name}");
        }
    }
    let pbr = layouts.builtin_layout(acacia_core::MaterialPipelineKind::Pbr);
    assert_eq!(
        pbr.property(pbr_material_keys::TILING.bits()),
        Ok(MaterialPropertyKind::Vec2)
    );
    assert_eq!(
        pbr.property(pbr_material_keys::EMISSIVE_COLOR.bits()),
        Ok(MaterialPropertyKind::Vec3)
    );
    assert_ne!(
        pbr.signature(),
        layouts
            .builtin_layout(acacia_core::MaterialPipelineKind::Unlit)
            .signature()
    );
}

#[test]
fn renderer_material_is_the_one_renderer_named() {
    let material = MaterialId(AssetId::new());
    let mesh = MeshRenderer::default().with_material(material.into());
    let billboard = BillboardRenderer::default().with_material(material.into());
    let decal = Decal::default().with_material(material.into());
    assert_eq!(renderer_material(Some(&mesh), None, None), Ok(material));
    assert_eq!(renderer_material(None, Some(&billboard), None), Ok(material));
    assert_eq!(renderer_material(None, None, Some(&decal)), Ok(material));
    assert_eq!(
        renderer_material(None, None, None),
        Err(MaterialOverrideError::MissingRenderer)
    );
    assert_eq!(
        renderer_material(Some(&mesh), None, Some(&decal)),
        Err(MaterialOverrideError::SeveralRenderers)
    );
    assert_eq!(
        renderer_material(Some(&mesh), Some(&billboard), None),
        Err(MaterialOverrideError::SeveralRenderers)
    );
}

#[test]
fn property_check_judges_key_and_kind_only_when_the_layout_is_known() {
    let material = MaterialId(AssetId::new());
    let unknown = MaterialBindingLayouts::new();
    assert_eq!(
        property_check(&unknown, material, key("anything"), MaterialPropertyKind::Vec4)
            .unwrap()
            .signature(),
        None
    );

    let layouts = published(material);
    let signature = project_layout().signature();
    assert_eq!(
        property_check(&layouts, material, key("tint"), MaterialPropertyKind::Color)
            .unwrap()
            .signature(),
        Some(signature)
    );
    assert_eq!(
        property_check(&layouts, material, key("tint"), MaterialPropertyKind::Vec4),
        Err(MaterialOverrideError::PropertyKindMismatch { key: key("tint") })
    );
    assert_eq!(
        property_check(&layouts, material, key("missing"), MaterialPropertyKind::Float),
        Err(MaterialOverrideError::UnknownProperty { key: key("missing") })
    );
}

#[test]
fn property_check_refuses_a_key_two_names_share() {
    let material = MaterialId(AssetId::new());
    let mut layouts = MaterialBindingLayouts::new();
    let layout = MaterialBindingLayout::from_rows(
        PROJECT_MATERIAL_BINDING_DOMAIN,
        &[
            ("tint", MaterialPropertyKind::Color),
            ("tint", MaterialPropertyKind::Color),
        ],
    );
    layouts.publish(material, layout, |_, _| [0; 4]);
    assert_eq!(
        property_check(&layouts, material, key("tint"), MaterialPropertyKind::Color),
        Err(MaterialOverrideError::PropertyKeyCollision { key: key("tint") })
    );
}

#[test]
fn uniform_write_refuses_non_finite_components_and_packs_the_rest_to_zero() {
    let overrides = MaterialOverrides::default();
    let property = checked(None, MaterialId(AssetId::new()));
    for (kind, value) in [
        (MaterialPropertyKind::Float, words(&[f32::NAN])),
        (MaterialPropertyKind::Vec3, words(&[0.0, 1.0, f32::INFINITY])),
        (MaterialPropertyKind::Color, words(&[0.0, 0.0, 0.0, f32::NEG_INFINITY])),
    ] {
        assert_eq!(
            check_set_uniform(&overrides, property, key("tint"), kind, value),
            Err(MaterialOverrideError::NotFinite { key: key("tint") }),
            "{kind:?}"
        );
    }
    let mut target = MaterialOverrides::default();
    let write = check_set_uniform(
        &target,
        property,
        key("tiling"),
        MaterialPropertyKind::Vec2,
        [1.0f32.to_bits(), 2.0f32.to_bits(), f32::NAN.to_bits(), 7],
    )
    .unwrap();
    apply_set(&mut target, write);
    assert_eq!(
        MaterialOverridesState::of(&target).value(key("tiling")),
        Some(MaterialOverrideValue::Uniform {
            kind: MaterialPropertyKind::Vec2,
            words: [1.0f32.to_bits(), 2.0f32.to_bits(), 0, 0],
        })
    );
}

#[test]
fn uniform_write_takes_any_integer_and_one_bit_bools() {
    let mut target = MaterialOverrides::default();
    let property = checked(None, MaterialId(AssetId::new()));
    for (name, kind, value) in [
        ("count", MaterialPropertyKind::Int, [(-3i32) as u32, 9, 9, 9]),
        ("mask", MaterialPropertyKind::UInt, [u32::MAX, 9, 9, 9]),
        ("lit", MaterialPropertyKind::Bool, [2, 9, 9, 9]),
    ] {
        let write = check_set_uniform(&target, property, key(name), kind, value).unwrap();
        apply_set(&mut target, write);
    }
    let state = MaterialOverridesState::of(&target);
    assert_eq!(
        state.value(key("count")),
        Some(MaterialOverrideValue::Uniform {
            kind: MaterialPropertyKind::Int,
            words: [(-3i32) as u32, 0, 0, 0],
        })
    );
    assert_eq!(
        state.value(key("mask")),
        Some(MaterialOverrideValue::Uniform {
            kind: MaterialPropertyKind::UInt,
            words: [u32::MAX, 0, 0, 0],
        })
    );
    assert_eq!(
        state.value(key("lit")),
        Some(MaterialOverrideValue::Uniform {
            kind: MaterialPropertyKind::Bool,
            words: [1, 0, 0, 0],
        })
    );
    assert_eq!(
        check_set_uniform(&target, property, key("foam"), MaterialPropertyKind::Texture, [0; 4]),
        Err(MaterialOverrideError::PropertyKindMismatch { key: key("foam") })
    );
}

#[test]
fn texture_write_refuses_nil_and_keeps_any_other_kind() {
    let mut target = MaterialOverrides::default();
    let property = checked(None, MaterialId(AssetId::new()));
    assert_eq!(
        check_set_texture(&target, property, key("foam"), TextureRef::nil()),
        Err(MaterialOverrideError::NilTexture { key: key("foam") })
    );
    let foam = texture();
    let write = check_set_texture(&target, property, key("foam"), foam).unwrap();
    apply_set(&mut target, write);
    assert_eq!(
        MaterialOverridesState::of(&target).value(key("foam")),
        Some(MaterialOverrideValue::Texture(foam))
    );
}

#[test]
fn a_set_holds_at_most_the_cap_but_replaces_a_key_it_holds() {
    let mut target = MaterialOverrides::default();
    let property = checked(None, MaterialId(AssetId::new()));
    for index in 0..MAX_MATERIAL_OVERRIDES {
        set(&mut target, property, &format!("p{index}"), index as f32);
    }
    assert_eq!(
        check_set_uniform(
            &target,
            property,
            key("one_more"),
            MaterialPropertyKind::Float,
            words(&[1.0])
        ),
        Err(MaterialOverrideError::TooManyOverrides)
    );
    set(&mut target, property, "p3", 30.0);
    let state = MaterialOverridesState::of(&target);
    assert_eq!(state.entries().len(), MAX_MATERIAL_OVERRIDES);
    assert_eq!(state.entries()[3].key(), key("p3"));
    assert_eq!(
        state.entries()[3].value(),
        MaterialOverrideValue::Uniform {
            kind: MaterialPropertyKind::Float,
            words: words(&[30.0]),
        }
    );
}

/// A set of `count` float entries, judged under a layout of the domain
/// `signature`.
fn bound(signature: u64, count: usize) -> MaterialOverrides {
    let mut world = World::new();
    install(&mut world);
    let material = MaterialId(AssetId::new());
    let entity = world.spawn();
    world.insert(entity, MeshRenderer::default().with_material(material.into()));
    let mut layouts = MaterialBindingLayouts::new();
    let rows: Vec<(String, MaterialPropertyKind)> = (0..count)
        .map(|index| (format!("p{index}"), MaterialPropertyKind::Float))
        .collect();
    let rows: Vec<(&str, MaterialPropertyKind)> = rows.iter().map(|(name, kind)| (name.as_str(), *kind)).collect();
    layouts.publish(
        material,
        MaterialBindingLayout::from_rows(&signature.to_le_bytes(), &rows),
        |_, _| [0; 4],
    );
    let property = pending();
    {
        let mut overrides = world.get_component_mut::<MaterialOverrides>(entity).unwrap();
        for index in 0..count {
            set(&mut overrides, property, &format!("p{index}"), index as f32);
        }
    }
    world.insert_resource(layouts);
    bind_material_overrides(&mut world);
    world.read_component::<MaterialOverrides>(entity).unwrap().clone()
}

fn install(world: &mut World) {
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<BillboardRenderer>("BillboardRenderer");
    world.register_component::<Decal>("Decal");
    install_material_overrides(world);
}

#[test]
fn a_write_removes_the_entries_checked_against_another_layout() {
    let mut target = bound(7, MAX_MATERIAL_OVERRIDES);
    let judged = MaterialOverridesState::of(&target).entries()[0].signature();
    let other = checked(Some(0), MaterialId(AssetId::new()));
    assert!(judged.is_some() && judged != other.signature());
    set(&mut target, other, "glow", 2.0);
    let entries = MaterialOverridesState::of(&target).entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(
        (entries[0].key(), entries[0].signature()),
        (key("glow"), other.signature())
    );
}

#[test]
fn a_held_write_removes_nothing_and_outlives_a_write_of_a_known_layout() {
    let mut target = bound(7, 2);
    let judged = MaterialOverridesState::of(&target).entries()[0].signature();
    set(&mut target, pending(), "p9", 1.0);
    let state = MaterialOverridesState::of(&target);
    assert_eq!(
        state
            .entries()
            .iter()
            .map(|entry| entry.signature())
            .collect::<Vec<_>>(),
        [judged, judged, None]
    );
    assert!(state.drawn_entries(judged.unwrap()).is_empty());

    let other = checked(Some(0), MaterialId(AssetId::new()));
    set(&mut target, other, "glow", 2.0);
    let entries = MaterialOverridesState::of(&target).entries();
    assert_eq!(
        entries
            .iter()
            .map(|entry| (entry.key(), entry.signature()))
            .collect::<Vec<_>>(),
        [(key("p9"), None), (key("glow"), other.signature())]
    );
}

#[test]
fn clearing_removes_one_key_or_all_and_keeps_the_capacity() {
    let mut target = bound(11, 3);
    apply_clear(&mut target, key("p1"));
    apply_clear(&mut target, key("never_set"));
    let state = MaterialOverridesState::of(&target);
    assert_eq!(
        state.entries().iter().map(|entry| entry.key()).collect::<Vec<_>>(),
        [key("p0"), key("p2")]
    );

    reserve_entries(&mut target, 40);
    assert_eq!(MaterialOverridesState::of(&target).entries().len(), 2);
    apply_clear_all(&mut target);
    assert!(MaterialOverridesState::of(&target).entries().is_empty());
}

#[test]
fn a_read_returns_a_drawn_or_held_override_of_its_kind() {
    let material = MaterialId(AssetId::new());
    let mut target = MaterialOverrides::default();
    set(&mut target, pending(), "glow", 0.75);
    let held = override_value(&target, pending(), key("glow"), MaterialPropertyKind::Float);
    assert_eq!(
        held,
        Ok(Some(MaterialOverrideValue::Uniform {
            kind: MaterialPropertyKind::Float,
            words: words(&[0.75]),
        }))
    );
    assert_eq!(
        override_value(&target, pending(), key("glow"), MaterialPropertyKind::Vec2),
        Err(MaterialOverrideError::PropertyKindMismatch { key: key("glow") })
    );
    assert_eq!(
        override_value(
            &target,
            checked(Some(0), material),
            key("tint"),
            MaterialPropertyKind::Color
        ),
        Ok(None)
    );

    let stale = bound(13, 1);
    assert_eq!(
        override_value(
            &stale,
            checked(Some(0), material),
            key("p0"),
            MaterialPropertyKind::Float
        ),
        Ok(None)
    );
}

#[test]
fn published_values_are_the_material_own_uniforms_by_key() {
    let material = MaterialId(AssetId::new());
    let layouts = published(material);
    assert_eq!(layouts.material_value(material, key("glow")), Some(words(&[0.25])));
    assert_eq!(
        layouts.material_value(material, key("tint")),
        Some(words(&[0.5, 0.5, 0.5, 1.0]))
    );
    assert_eq!(layouts.material_value(material, key("foam")), None);
    assert_eq!(layouts.material_value(material, key("missing")), None);
    assert_eq!(layouts.material_value(MaterialId(AssetId::new()), key("glow")), None);
}

#[test]
fn builtin_publish_shares_the_kind_layout() {
    let material = MaterialId(AssetId::new());
    let mut layouts = MaterialBindingLayouts::new();
    layouts.publish_builtin(material, acacia_core::MaterialPipelineKind::Lit, |key, kind| {
        assert_ne!(kind, MaterialPropertyKind::Texture);
        if key == lit_material_keys::SHININESS {
            words(&[32.0])
        } else {
            [0; 4]
        }
    });
    assert_eq!(
        layouts.layout(material).map(MaterialBindingLayout::signature),
        Some(
            layouts
                .builtin_layout(acacia_core::MaterialPipelineKind::Lit)
                .signature()
        )
    );
    assert_eq!(
        layouts.material_value(material, lit_material_keys::SHININESS),
        Some(words(&[32.0]))
    );
    assert_eq!(layouts.layout_count(), 4);
}

#[test]
fn retain_drops_unheld_materials_and_unused_layouts_but_the_builtin_ones() {
    let kept = MaterialId(AssetId::new());
    let dropped = MaterialId(AssetId::new());
    let mut layouts = published(dropped);
    layouts.publish_builtin(kept, acacia_core::MaterialPipelineKind::Unlit, |_, _| [0; 4]);
    assert_eq!((layouts.material_count(), layouts.layout_count()), (2, 5));
    layouts.retain(|material| material == kept);
    assert_eq!((layouts.material_count(), layouts.layout_count()), (1, 4));
    assert!(layouts.layout(dropped).is_none());
    assert!(layouts.layout(kept).is_some());
    layouts.retain(|_| false);
    assert_eq!((layouts.material_count(), layouts.layout_count()), (0, 4));
}

#[test]
fn override_errors_name_the_key() {
    let key = key("tint");
    assert_eq!(
        MaterialOverrideError::UnknownProperty { key }.to_string(),
        format!("the renderer's material has no property with key {key:?}")
    );
    assert_eq!(
        MaterialOverrideError::TooManyOverrides.to_string(),
        "the renderer already holds the most material overrides a set takes"
    );
}

#[test]
fn error_codes_are_the_places_of_the_csharp_enum() {
    let key = MaterialPropertyKey::new("tint");
    let errors = [
        MaterialOverrideError::MissingRenderer,
        MaterialOverrideError::SeveralRenderers,
        MaterialOverrideError::MissingMaterialLayouts,
        MaterialOverrideError::UnknownProperty { key },
        MaterialOverrideError::PropertyKindMismatch { key },
        MaterialOverrideError::PropertyKeyCollision { key },
        MaterialOverrideError::NotFinite { key },
        MaterialOverrideError::NilTexture { key },
        MaterialOverrideError::TooManyOverrides,
    ];
    assert_eq!(
        errors.map(crate::engine::material_override_error_code),
        [0, 1, 2, 3, 4, 5, 6, 7, 8]
    );
}

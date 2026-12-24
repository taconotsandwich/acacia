use acacia_core::MaterialPipelineKind;
use acacia_render::material::MaterialPropertyKind;
use acacia_render3d::engine::MaterialBindingLayouts;

use super::*;

const KINDS: [MaterialPipelineKind; 4] = [
    MaterialPipelineKind::Unlit,
    MaterialPipelineKind::Lit,
    MaterialPipelineKind::Pbr,
    MaterialPipelineKind::Stylized,
];

fn material_of(kind: MaterialPipelineKind) -> Box<dyn Material> {
    match kind {
        MaterialPipelineKind::Unlit => Box::new(UnlitMaterial::default()),
        MaterialPipelineKind::Lit => Box::new(LitMaterial::default()),
        MaterialPipelineKind::Pbr => Box::new(PbrMaterial::default()),
        MaterialPipelineKind::Stylized => Box::new(StylizedMaterial::default()),
    }
}

/// Words a property of `kind` could hold, unlike any default value.
fn sample(kind: MaterialPropertyKind) -> [u32; 4] {
    let words = [0.375f32, 0.25, 0.5, 0.75].map(f32::to_bits);
    let count = kind.uniform_word_count().unwrap();
    let mut packed = [0; 4];
    packed[..count].copy_from_slice(&words[..count]);
    packed
}

#[test]
fn every_layout_row_has_a_field_or_a_texture_slot() {
    let layouts = MaterialBindingLayouts::new();
    for kind in KINDS {
        let layout = layouts.builtin_layout(kind);
        let mut textures = Vec::new();
        for (key, property_kind, _) in layout.properties() {
            let key = acacia_render3d::engine::material_property_key_from_bits(key);
            if property_kind == MaterialPropertyKind::Texture {
                assert!(field(kind, key).is_none(), "{kind:?} {key:?}");
                textures.push(texture_slot(kind, key).unwrap_or_else(|| panic!("{kind:?} {key:?} fills a slot")));
            } else {
                assert!(field(kind, key).is_some(), "{kind:?} {key:?}");
                assert!(texture_slot(kind, key).is_none(), "{kind:?} {key:?}");
            }
        }
        textures.sort_unstable();
        assert_eq!(textures, (0..textures.len()).collect::<Vec<_>>(), "{kind:?}");
        let fields = layout.row_count() - textures.len();
        assert_eq!(material_fields(kind).len(), fields, "{kind:?}");
        assert_eq!(material_textures(kind).len(), textures.len(), "{kind:?}");
    }
}

#[test]
fn texture_slots_follow_the_binding_order() {
    let pbr = MaterialPipelineKind::Pbr;
    assert_eq!(texture_slot(pbr, pbr_material_keys::ALBEDO_TEXTURE), Some(0));
    assert_eq!(texture_slot(pbr, pbr_material_keys::NORMAL_TEXTURE), Some(1));
    assert_eq!(
        texture_slot(pbr, pbr_material_keys::METALLIC_ROUGHNESS_TEXTURE),
        Some(2)
    );
    assert_eq!(texture_slot(pbr, pbr_material_keys::EMISSIVE_TEXTURE), Some(3));
    assert_eq!(texture_slot(pbr, pbr_material_keys::ANISOTROPY_TEXTURE), Some(9));
    let stylized = MaterialPipelineKind::Stylized;
    assert_eq!(texture_slot(stylized, stylized_material_keys::SHADE_TEXTURE), Some(2));
    assert_eq!(
        texture_slot(stylized, stylized_material_keys::OUTLINE_MASK_TEXTURE),
        Some(7)
    );
    assert_eq!(
        texture_slot(MaterialPipelineKind::Unlit, unlit_material_keys::ALBEDO_TEXTURE),
        Some(0)
    );
    assert_eq!(
        texture_slot(MaterialPipelineKind::Lit, lit_material_keys::ALBEDO_TEXTURE),
        Some(0)
    );
    assert_eq!(texture_slot(pbr, pbr_material_keys::BASE_COLOR), None);
}

#[test]
fn each_field_reads_back_what_it_wrote() {
    let layouts = MaterialBindingLayouts::new();
    for kind in KINDS {
        let mut material = material_of(kind);
        for (key, property_kind, _) in layouts.builtin_layout(kind).properties() {
            let key = acacia_render3d::engine::material_property_key_from_bits(key);
            if property_kind == MaterialPropertyKind::Texture || key == pbr_material_keys::ALPHA_CUTOFF {
                continue;
            }
            let field = field(kind, key).unwrap();
            let words = sample(property_kind);
            assert_ne!(field.read(&*material), Some(words), "{kind:?} {key:?}");
            assert_eq!(field.write(&mut *material, words), Some(()), "{kind:?} {key:?}");
            assert_eq!(field.read(&*material), Some(words), "{kind:?} {key:?}");
        }
    }
}

#[test]
fn a_field_refuses_a_material_of_another_kind() {
    let field = field(MaterialPipelineKind::Pbr, pbr_material_keys::BASE_COLOR).unwrap();
    let mut unlit = UnlitMaterial::default();
    assert_eq!(field.read(&unlit), None);
    assert_eq!(field.write(&mut unlit, sample(MaterialPropertyKind::Color)), None);
    assert_eq!(unlit.base_color, UnlitMaterial::default().base_color);
}

#[test]
fn alpha_cutoff_replaces_only_a_cutoff_and_never_switches_the_mode() {
    let field = field(MaterialPipelineKind::Unlit, unlit_material_keys::ALPHA_CUTOFF).unwrap();
    let cutoff = [0.75f32.to_bits(), 0, 0, 0];
    for mode in [AlphaMode::Opaque, AlphaMode::Blend] {
        let mut material = UnlitMaterial {
            alpha_mode: mode,
            ..Default::default()
        };
        assert_eq!(field.read(&material), None);
        assert_eq!(field.write(&mut material, cutoff), Some(()));
        assert_eq!(material.alpha_mode, mode);
    }
    let mut material = UnlitMaterial {
        alpha_mode: AlphaMode::Cutoff(0.25),
        ..Default::default()
    };
    assert_eq!(field.read(&material), Some([0.25f32.to_bits(), 0, 0, 0]));
    field.write(&mut material, cutoff).unwrap();
    assert_eq!(material.alpha_mode, AlphaMode::Cutoff(0.75));
}

#[test]
fn lobe_values_keep_the_lobe_flags() {
    let mut material = PbrMaterial::default();
    let flags = material.lobe_flags;
    for (key, words) in [
        (pbr_material_keys::CLEARCOAT, sample(MaterialPropertyKind::Float)),
        (pbr_material_keys::IOR, [1.9f32.to_bits(), 0, 0, 0]),
        (pbr_material_keys::TRANSMISSION, sample(MaterialPropertyKind::Float)),
        (pbr_material_keys::SHEEN_COLOR, sample(MaterialPropertyKind::Vec3)),
    ] {
        field(MaterialPipelineKind::Pbr, key)
            .unwrap()
            .write(&mut material, words)
            .unwrap();
        assert_eq!(material.lobe_flags, flags, "{key:?}");
    }
    assert_eq!(material.ior, 1.9);
}

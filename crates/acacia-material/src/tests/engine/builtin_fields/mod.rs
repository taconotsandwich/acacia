use std::any::Any;
use std::mem::{offset_of, size_of};

use acacia_core::MaterialPipelineKind;

use super::*;
use crate::engine::MaterialEngine;

/// A field as the table describes it: name, kind, byte offset, byte size
/// and whether a write recomputes the PBR lobe flags.
type Row = (&'static str, BuiltinFieldKind, usize, usize, bool);

/// The rows a kind's name lists described before the generated table
/// replaced them, in the lists' own grammar.
macro_rules! hand_rows {
    (
        $material:ty;
        floats [$($float:ident),*];
        rgba [$($rgba:ident),*];
        rgb [$($rgb:ident),*];
        lobes [$($lobe:literal),*]
    ) => {{
        const LOBES: &[&str] = &[$($lobe),*];
        vec![
            $((
                stringify!($float),
                BuiltinFieldKind::Float,
                offset_of!($material, $float),
                size_of::<f32>(),
                LOBES.contains(&stringify!($float)),
            ),)*
            $((
                stringify!($rgba),
                BuiltinFieldKind::Rgba,
                offset_of!($material, $rgba),
                size_of::<Color>(),
                LOBES.contains(&stringify!($rgba)),
            ),)*
            $((
                stringify!($rgb),
                BuiltinFieldKind::Rgb,
                offset_of!($material, $rgb),
                size_of::<[f32; 3]>(),
                LOBES.contains(&stringify!($rgb)),
            ),)*
            (
                "alpha_cutoff",
                BuiltinFieldKind::AlphaCutoff,
                offset_of!($material, alpha_mode),
                size_of::<AlphaMode>(),
                false,
            ),
        ]
    }};
}

fn built_in_kinds() -> Vec<(Box<dyn Material>, Vec<Row>)> {
    vec![
        (
            Box::new(UnlitMaterial::default()),
            hand_rows!(UnlitMaterial; floats [uv_rotation]; rgba [base_color]; rgb []; lobes []),
        ),
        (
            Box::new(LitMaterial::default()),
            hand_rows!(LitMaterial; floats [shininess]; rgba [base_color]; rgb []; lobes []),
        ),
        (
            Box::new(PbrMaterial::default()),
            hand_rows!(PbrMaterial;
            floats [metallic, roughness, normal_scale, occlusion_strength, emissive_strength, uv_rotation,
                clearcoat, clearcoat_roughness, sheen_roughness, ior, specular, transmission, thickness,
                attenuation_distance, anisotropy_strength, anisotropy_rotation];
            rgba [base_color];
            rgb [emissive_color, sheen_color, specular_color, attenuation_color];
            lobes [
                "clearcoat", "sheen_color", "ior", "specular", "specular_color", "transmission",
                "anisotropy_strength"
            ]),
        ),
        (
            Box::new(StylizedMaterial::default()),
            hand_rows!(StylizedMaterial;
                floats [
                    shadow_strength, shadow_threshold, shadow_softness, matcap_strength, rim_strength,
                    rim_width, outline_width
                ];
                rgba [base_color, shade_color, rim_color, outline_color];
                rgb [];
                lobes []),
        ),
    ]
}

fn row(name: &'static str, field: &BuiltinMaterialField) -> Row {
    (
        name,
        field.kind,
        field.offset as usize,
        field.bytes as usize,
        field.updates_pbr_lobes,
    )
}

fn sample(kind: BuiltinFieldKind) -> BuiltinFieldValue {
    match kind {
        BuiltinFieldKind::Float => BuiltinFieldValue::Float(0.375),
        BuiltinFieldKind::Rgba => BuiltinFieldValue::Rgba(Color::new(0.125, 0.25, 0.5, 0.75)),
        BuiltinFieldKind::Rgb => BuiltinFieldValue::Rgb([0.125, 0.25, 0.5]),
        BuiltinFieldKind::AlphaCutoff => BuiltinFieldValue::AlphaCutoff(0.375),
    }
}

fn other_kind(value: BuiltinFieldValue) -> BuiltinFieldValue {
    match value {
        BuiltinFieldValue::Float(_) => BuiltinFieldValue::Rgb([0.5; 3]),
        _ => BuiltinFieldValue::Float(0.5),
    }
}

/// A material outside the built-in kinds that routes like an unlit one.
struct CustomMaterial;

impl MaterialEngine for CustomMaterial {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn pipeline_kind(&self) -> MaterialPipelineKind {
        MaterialPipelineKind::Unlit
    }
}

impl Material for CustomMaterial {
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Opaque
    }
}

#[test]
fn generated_tables_match_the_name_lists_they_replace() {
    for (material, mut expected) in built_in_kinds() {
        let mut generated: Vec<Row> = material_fields(&*material)
            .iter()
            .map(|(name, field)| row(name, field))
            .collect();
        generated.sort_by_key(|row| row.0);
        expected.sort_by_key(|row| row.0);
        assert_eq!(generated, expected, "{:?}", material.pipeline_kind());
    }
}

#[test]
fn resolve_finds_each_listed_field_and_nothing_else() {
    let off_list = [
        "tiling",
        "offset",
        "albedo_texture",
        "alpha_mode",
        "double_sided",
        "lobe_flags",
        "Metallic",
        "",
    ];
    for (material, expected) in built_in_kinds() {
        for &(name, ..) in &expected {
            let field = resolve(&*material, name).unwrap_or_else(|| panic!("{name} resolves"));
            assert!(expected.contains(&row(name, &field)), "{name}");
        }
        for name in off_list {
            assert!(resolve(&*material, name).is_none(), "{name}");
        }
    }
    assert!(resolve(&UnlitMaterial::default(), "shininess").is_none());
    assert!(resolve(&LitMaterial::default(), "uv_rotation").is_none());
    assert!(resolve(&PbrMaterial::default(), "shade_color").is_none());
    assert!(resolve(&StylizedMaterial::default(), "metallic").is_none());
}

#[test]
fn materials_outside_the_built_in_kinds_have_no_fields() {
    assert!(material_fields(&CustomMaterial).is_empty());
    assert!(resolve(&CustomMaterial, "base_color").is_none());
}

#[test]
fn each_field_reads_back_what_it_wrote_and_refuses_another_kind() {
    for (mut material, expected) in built_in_kinds() {
        for (name, kind, ..) in expected {
            let field = resolve(&*material, name).unwrap();
            let value = sample(kind);
            let before = field.read(&*material);
            assert_eq!(field.write(&mut *material, other_kind(value)), None, "{name}");
            assert_eq!(field.read(&*material), before, "{name}");
            assert_eq!(field.write(&mut *material, value), Some(()), "{name}");
            assert_eq!(field.read(&*material), Some(value), "{name}");
        }
    }
}

#[test]
fn a_field_refuses_a_material_of_another_kind() {
    let field = resolve(&PbrMaterial::default(), "base_color").unwrap();
    let mut unlit = UnlitMaterial::default();
    assert_eq!(field.read(&unlit), None);
    assert_eq!(field.write(&mut unlit, sample(BuiltinFieldKind::Rgba)), None);
    assert_eq!(unlit.base_color, UnlitMaterial::default().base_color);
}

#[test]
fn alpha_cutoff_reads_only_in_cutoff_mode() {
    let mut material = UnlitMaterial {
        alpha_mode: AlphaMode::Blend,
        ..Default::default()
    };
    let field = resolve(&material, "alpha_cutoff").unwrap();
    assert_eq!(field.read(&material), None);
    material.alpha_mode = AlphaMode::Cutoff(0.25);
    assert_eq!(field.read(&material), Some(BuiltinFieldValue::AlphaCutoff(0.25)));
}

#[test]
fn only_lobe_fields_recompute_the_pbr_lobe_flags() {
    let mut material = PbrMaterial::default();
    let clearcoat = resolve(&material, "clearcoat").unwrap();
    clearcoat.write(&mut material, BuiltinFieldValue::Float(0.5)).unwrap();
    assert_ne!(material.lobe_flags & MATERIAL_FLAG_CLEARCOAT, 0);

    material.clearcoat = 0.0;
    let metallic = resolve(&material, "metallic").unwrap();
    metallic.write(&mut material, BuiltinFieldValue::Float(0.5)).unwrap();
    assert_ne!(material.lobe_flags & MATERIAL_FLAG_CLEARCOAT, 0);

    let sheen_color = resolve(&material, "sheen_color").unwrap();
    sheen_color
        .write(&mut material, BuiltinFieldValue::Rgb([0.0; 3]))
        .unwrap();
    assert_eq!(material.lobe_flags & MATERIAL_FLAG_CLEARCOAT, 0);
}

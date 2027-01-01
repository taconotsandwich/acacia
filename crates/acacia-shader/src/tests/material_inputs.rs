use super::MaterialInputError as E;
use super::*;

fn inputs(
    is_surface: bool,
    properties: &[(&str, MaterialInputType)],
    samplers: &[&str],
) -> Result<MaterialInputs, MaterialInputError> {
    MaterialInputs::new(3, is_surface, properties.iter().copied(), samplers.iter().copied())
}

const EVERY_TYPE: &[(&str, MaterialInputType)] = &[
    ("count", MaterialInputType::Int),
    ("flags", MaterialInputType::UInt),
    ("gain", MaterialInputType::Float),
    ("offset", MaterialInputType::Vec2),
    ("axis", MaterialInputType::Vec3),
    ("tint", MaterialInputType::Vec4),
    ("sky", MaterialInputType::TextureCube),
    ("layers", MaterialInputType::Texture2DArray),
    ("albedo", MaterialInputType::Texture2D),
];

#[test]
fn the_declaration_places_every_input_where_naga_does() {
    let inputs = inputs(true, EVERY_TYPE, &["linear", "clamped"]).unwrap();
    let module = naga::front::wgsl::parse_str(&inputs.declare_after("")).unwrap();

    let variable = |name: &str| {
        let (_, variable) = module
            .global_variables
            .iter()
            .find(|(_, variable)| variable.name.as_deref() == Some(name))
            .unwrap();
        let binding = variable.binding.unwrap();
        assert_eq!(binding.group, 3);
        (variable, Some(binding.binding))
    };
    let (material, binding) = variable("material");
    assert_eq!(binding, inputs.uniform_binding());
    let naga::TypeInner::Struct { members, span } = &module.types[material.ty].inner else {
        panic!("material is a struct");
    };
    assert_eq!(*span, inputs.uniform_size());
    assert_eq!(members.len(), 8);
    for member in members {
        let name = member.name.as_deref().unwrap();
        assert_eq!(Some(member.offset), inputs.uniform_offset(name), "{name}");
    }
    for name in ["sky", "layers", "albedo"] {
        assert_eq!(variable(name).1, inputs.texture_binding(name), "{name}");
    }
    for name in ["linear", "clamped"] {
        assert_eq!(variable(name).1, inputs.sampler_binding(name), "{name}");
    }
    assert_eq!(inputs.uniform_offset("albedo"), None);
    assert_eq!(inputs.texture_binding("tint"), None);
    assert_eq!(inputs.sampler_binding("albedo"), None);
}

#[test]
fn the_order_of_the_lists_does_not_matter() {
    let listed = inputs(true, EVERY_TYPE, &["linear", "clamped"]).unwrap();
    let reversed: Vec<_> = EVERY_TYPE.iter().rev().copied().collect();
    assert_eq!(listed, inputs(true, &reversed, &["clamped", "linear"]).unwrap());
    assert_ne!(listed, inputs(false, EVERY_TYPE, &["linear", "clamped"]).unwrap());
}

#[test]
fn a_shader_without_numbers_has_no_uniform() {
    let inputs = inputs(false, &[("albedo", MaterialInputType::Texture2D)], &["linear"]).unwrap();
    assert_eq!(inputs.uniform_binding(), None);
    assert_eq!(inputs.uniform_size(), 0);
    assert_eq!(
        inputs.declare_after("fn a() {}"),
        "fn a() {}\n@group(3) @binding(1) var albedo: texture_2d<f32>;\n@group(3) @binding(2) var linear: sampler;\n"
    );
}

#[test]
fn a_name_the_shader_cannot_use_is_refused() {
    let property = |name: &str| inputs(false, &[(name, MaterialInputType::Float)], &[]).unwrap_err();
    let kind = "property";
    assert_eq!(property(""), E::EmptyName { kind });
    for name in ["_", "2d", "base color", "a__b"] {
        let name = name.to_owned();
        assert_eq!(
            property(&name),
            E::InvalidIdentifier {
                kind,
                name: name.clone()
            }
        );
    }
    for (name, language) in [("fn", "WGSL"), ("sampler2D", "GLSL")] {
        let name = name.to_owned();
        assert_eq!(
            property(&name),
            E::ReservedName {
                kind,
                name: name.clone(),
                language
            }
        );
    }
    for name in ["material", "_acacia_alpha_cutoff", "acacia_camera", "AcaciaMaterial"] {
        let name = name.to_owned();
        assert_eq!(
            property(&name),
            E::EngineOwnedName {
                kind,
                name: name.clone()
            }
        );
    }
    let duplicate = inputs(false, &[("map", MaterialInputType::Texture2D)], &["map"]);
    assert_eq!(
        duplicate.unwrap_err(),
        E::DuplicateName {
            kind: "sampler",
            name: "map".into()
        }
    );
}

#[test]
fn a_binding_in_a_comment_is_no_declaration() {
    let source = "// @group(3) @binding(0) var a: sampler;\n/* @binding(1) */\n@vertex fn vs() {}\n";
    assert_eq!(refuse_authored_material_bindings("a.wgsl", source), Ok(()));
}

#[test]
fn an_authored_binding_is_named_with_its_line() {
    for (source, name, line) in [
        (
            "/* é\n */\n@group(3) @binding(0) var<uniform> material: Params;",
            "material",
            3,
        ),
        ("fn a() {}\n@ binding(1) @group(3)\nvar map: texture_2d<f32>;", "map", 2),
        (
            "#ifdef MASKED\n@group(3) @binding(2) var linear : sampler;\n#endif",
            "linear",
            2,
        ),
    ] {
        assert_eq!(
            refuse_authored_material_bindings("a.wgsl", source),
            Err(AuthoredMaterialBinding {
                name: name.into(),
                file: "a.wgsl".into(),
                line
            })
        );
    }
}

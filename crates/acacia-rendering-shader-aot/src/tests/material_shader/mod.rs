use super::*;
use crate::{MaterialShaderCompileError, compile_material_shader_descriptor};
use acacia_render::material::{
    MaterialBlendMode, MaterialCullMode, MaterialPassDescriptor, MaterialPassTag, MaterialPropertyDescriptor,
    MaterialPropertyKind, MaterialShaderDescriptor, MaterialShaderRenderDescriptor,
};
use acacia_value::Value;
use std::collections::BTreeMap;

const SHADER_ID: &str = "22222222-2222-2222-2222-222222222222";

fn shader_source() -> String {
    format!(
        r#"#import "{}"

@vertex
fn vs_surface(
    input: AcaciaSurfaceVertexInput,
    @builtin(instance_index) instance_index: u32,
) -> AcaciaSurfaceVertexOutput {{
    return acacia_surface_vertex(input, instance_index);
}}

@vertex
fn vs_outline(
    input: AcaciaSurfaceVertexInput,
    @builtin(instance_index) instance_index: u32,
) -> AcaciaSurfaceVertexOutput {{
    let position = input.position + input.normal * material.rim_width;
    return acacia_surface_vertex_at(input, instance_index, position, input.normal);
}}

@fragment
fn fs_surface(input: AcaciaSurfaceVertexOutput) -> @location(0) vec4<f32> {{
    let texel = textureSample(albedo_texture, main_sampler, input.uv);
    return texel * material.base_color * f32(material.enabled);
}}
"#,
        acacia_shader_aot::SURFACE_SHADER_IMPORT
    )
}

fn passes_mut(descriptor: &mut MaterialShaderDescriptor) -> &mut Vec<MaterialPassDescriptor> {
    match &mut descriptor.render {
        MaterialShaderRenderDescriptor::Passes { passes } => passes,
        render => panic!("expected explicit passes, got {render:?}"),
    }
}

fn descriptor() -> MaterialShaderDescriptor {
    serde_json::from_value(serde_json::json!({
        "schema": acacia_render::material::MATERIAL_SHADER_SCHEMA,
        "shader": SHADER_ID,
        "properties": [
            {
                "kind": "color",
                "name": "base_color",
                "default": {"color": {"r": 1.0, "g": 0.5, "b": 0.25, "a": 1.0}}
            },
            { "kind": "float", "name": "rim_width", "default": {"float": 0.02} },
            { "kind": "bool", "name": "enabled", "default": {"bool": true} },
            {
                "kind": "texture",
                "name": "albedo_texture",
                "sampler": "main_sampler",
                "color_space": "srgb",
                "default": {"asset": "00000000-0000-0000-0000-000000000000"}
            }
        ],
        "samplers": [{ "name": "main_sampler", "state": {} }],
        "passes": [
            {
                "name": "outline",
                "vertex_entry": "vs_outline",
                "fragment_entry": "fs_surface",
                "cull": "front"
            },
            {
                "name": "surface",
                "vertex_entry": "vs_surface",
                "fragment_entry": "fs_surface"
            }
        ]
    }))
    .unwrap()
}

fn compile(
    descriptor: &MaterialShaderDescriptor,
    source: String,
) -> Result<acacia_render::material::MaterialShader, MaterialShaderCompileError> {
    compile_material_shader_descriptor(
        descriptor,
        &ProjectShaderSource {
            surface: None,
            library_key: format!("project://{}", descriptor.shader.id()),
            virtual_path: "assets/shaders/material.wgsl".to_string(),
            source,
        },
        &BTreeMap::new(),
    )
}

#[test]
fn compiler_bakes_uniform_offsets_bindings_and_ordered_passes() {
    let compiled = compile(&descriptor(), shader_source()).unwrap();

    assert_eq!(compiled.uniform_size, 32);
    assert_eq!(
        compiled.uniform_visibility,
        acacia_rhi::ShaderStages::VERTEX | acacia_rhi::ShaderStages::FRAGMENT
    );
    assert_eq!(compiled.properties[0].kind, MaterialPropertyKind::Color);
    assert_eq!(compiled.properties[0].offset, 0);
    assert_eq!(compiled.properties[1].kind, MaterialPropertyKind::Float);
    assert_eq!(compiled.properties[1].offset, 20);
    assert_eq!(compiled.properties[2].kind, MaterialPropertyKind::Bool);
    assert_eq!(compiled.properties[2].offset, 16);
    assert_eq!(compiled.properties[3].kind, MaterialPropertyKind::Texture);
    let texture = compiled.properties[3].texture.unwrap();
    assert_eq!(texture.binding, 1);
    assert_eq!(texture.sampler_binding, 2);
    assert_eq!(texture.visibility, acacia_rhi::ShaderStages::FRAGMENT);
    assert_eq!(compiled.samplers[0].binding, 2);
    assert_eq!(compiled.samplers[0].visibility, acacia_rhi::ShaderStages::FRAGMENT);
    assert_eq!(
        compiled
            .render
            .explicit_passes()
            .unwrap()
            .iter()
            .map(|pass| pass.name.as_str())
            .collect::<Vec<_>>(),
        ["outline", "surface"]
    );
    let compiled_passes = compiled.render.explicit_passes().unwrap();
    assert_eq!(compiled_passes[0].cull, MaterialCullMode::Front);
    assert!(compiled_passes.iter().all(|pass| pass.depth_write));
    assert!(compiled_passes.iter().all(|pass| pass.tag == MaterialPassTag::OPAQUE));
    assert_ne!(compiled.abi_digest, [0; 32]);
    assert_ne!(compiled.interface_digest, [0; 32]);
    assert_ne!(compiled.descriptor_digest, [0; 32]);
}

#[test]
fn descriptor_digest_covers_pass_state_and_shader_interface() {
    let base = descriptor();
    let compiled = compile(&base, shader_source()).unwrap();

    let mut changed_pass = base.clone();
    let passes = passes_mut(&mut changed_pass);
    passes[0].cull = MaterialCullMode::Back;
    let changed_pass = compile(&changed_pass, shader_source()).unwrap();
    assert_ne!(compiled.descriptor_digest, changed_pass.descriptor_digest);

    let changed_source = shader_source().replace("material.rim_width;", "material.rim_width * 1.0;");
    let changed_source = compile(&base, changed_source).unwrap();
    assert_ne!(compiled.interface_digest, changed_source.interface_digest);
    assert_ne!(compiled.descriptor_digest, changed_source.descriptor_digest);
}

#[test]
fn compiler_rejects_a_transparent_pass_without_a_blend_mode() {
    let mut invalid_pass = descriptor();
    let passes = passes_mut(&mut invalid_pass);
    passes[0].tag = MaterialPassTag::TRANSPARENT;
    passes[0].blend = MaterialBlendMode::Opaque;
    let error = compile(&invalid_pass, shader_source()).unwrap_err();
    assert!(
        matches!(&error, MaterialShaderCompileError::TransparentPassNeedsBlend { .. }),
        "{error:?}"
    );
}

#[test]
fn a_custom_tag_compiles_and_the_baked_pass_carries_its_name() {
    let mut custom = descriptor();
    passes_mut(&mut custom)[0].tag = MaterialPassTag::new("outline");
    passes_mut(&mut custom)[0].blend = MaterialBlendMode::Alpha;
    let compiled = compile(&custom, shader_source()).unwrap();

    assert_eq!(
        compiled.render.explicit_passes().unwrap()[0].tag,
        MaterialPassTag::new("outline")
    );
    assert_eq!(compiled.render.explicit_passes().unwrap()[0].tag.name(), "outline");
    assert_eq!(
        compiled.render.explicit_passes().unwrap()[0].blend,
        MaterialBlendMode::Alpha
    );
    assert!(compiled.render.explicit_passes().unwrap()[0].depth_write);
    assert_eq!(
        compiled.render.explicit_passes().unwrap()[1].tag,
        MaterialPassTag::OPAQUE
    );

    let mut vertex_only = custom.clone();
    passes_mut(&mut vertex_only)[0].fragment_entry = None;
    let compiled = compile(&vertex_only, shader_source()).unwrap();
    assert_eq!(compiled.render.explicit_passes().unwrap()[0].fragment_entry, None);
}

#[test]
fn compiler_holds_the_built_in_tags_to_their_pass_contracts() {
    for tag in [MaterialPassTag::OPAQUE, MaterialPassTag::TRANSPARENT] {
        let mut vertex_only = descriptor();
        passes_mut(&mut vertex_only)[0].tag = tag.clone();
        passes_mut(&mut vertex_only)[0].blend = MaterialBlendMode::Alpha;
        passes_mut(&mut vertex_only)[0].fragment_entry = None;
        let error = compile(&vertex_only, shader_source()).unwrap_err();
        assert!(
            matches!(&error, MaterialShaderCompileError::PassRequiresFragmentEntry { tag: found, name }
                if *found == tag && name == "outline"),
            "{error:?}"
        );
    }
    for tag in [MaterialPassTag::SHADOW, MaterialPassTag::DEPTH_ONLY] {
        let mut vertex_only = descriptor();
        passes_mut(&mut vertex_only)[0].tag = tag.clone();
        passes_mut(&mut vertex_only)[0].fragment_entry = None;
        let compiled = compile(&vertex_only, shader_source()).unwrap();
        assert_eq!(compiled.render.explicit_passes().unwrap()[0].tag, tag);
        assert!(compiled.render.explicit_passes().unwrap()[0].depth_write);
    }
    for tag in [
        MaterialPassTag::OPAQUE,
        MaterialPassTag::SHADOW,
        MaterialPassTag::DEPTH_ONLY,
    ] {
        let mut blended = descriptor();
        passes_mut(&mut blended)[0].tag = tag.clone();
        passes_mut(&mut blended)[0].blend = MaterialBlendMode::Additive;
        let error = compile(&blended, shader_source()).unwrap_err();
        assert!(
            matches!(&error, MaterialShaderCompileError::PassCannotBlend { tag: found, .. } if *found == tag),
            "{error:?}"
        );
        assert_eq!(
            error.to_string(),
            format!("{tag} material pass 'outline' cannot enable color blending")
        );
    }
    let mut transparent = descriptor();
    passes_mut(&mut transparent)[0].tag = MaterialPassTag::TRANSPARENT;
    passes_mut(&mut transparent)[0].blend = MaterialBlendMode::Alpha;
    let compiled = compile(&transparent, shader_source()).unwrap();
    assert!(!compiled.render.explicit_passes().unwrap()[0].depth_write);
}

#[test]
fn compiler_rejects_a_pass_tag_that_is_not_an_identifier() {
    let mut dashed = descriptor();
    passes_mut(&mut dashed)[0].tag = MaterialPassTag::new("out-line");
    let error = compile(&dashed, shader_source()).unwrap_err();
    assert!(
        matches!(&error, MaterialShaderCompileError::InvalidIdentifier { kind: "material pass tag", name }
            if name == "out-line"),
        "{error:?}"
    );

    let mut empty = descriptor();
    passes_mut(&mut empty)[0].tag = MaterialPassTag::new("");
    let error = compile(&empty, shader_source()).unwrap_err();
    assert!(
        matches!(
            &error,
            MaterialShaderCompileError::EmptyName {
                kind: "material pass tag"
            }
        ),
        "{error:?}"
    );
}

#[test]
fn compiler_rejects_material_resources_unused_by_declared_passes() {
    let source = shader_source().replace(
        "let texel = textureSample(albedo_texture, main_sampler, input.uv);",
        "let texel = vec4<f32>(1.0);",
    );
    let error = compile(&descriptor(), source).unwrap_err();
    assert!(
        matches!(
            &error,
            MaterialShaderCompileError::UnusedMaterialResource { label }
                if label == "material texture 'albedo_texture'"
        ),
        "{error:?}"
    );
}

#[test]
fn compiler_rejects_an_input_the_shader_declares_itself() {
    for (binding, name) in [
        (
            "@group(3) @binding(3) var extra_texture: texture_2d<f32>;",
            "extra_texture",
        ),
        ("@group(0) @binding(1) var<uniform> forbidden: vec4<f32>;", "forbidden"),
        ("@binding(0) @group(3)\nvar<uniform> material: vec4<f32>;", "material"),
    ] {
        let source = format!("{}{binding}\n", shader_source());
        let line = shader_source().lines().count() as u32 + 1;
        let error = compile(&descriptor(), source).unwrap_err();
        let MaterialShaderCompileError::AuthoredInput(authored) = &error else {
            panic!("{error:?}");
        };
        assert_eq!(authored.name, name);
        assert_eq!(
            (authored.file.as_str(), authored.line),
            ("assets/shaders/material.wgsl", line)
        );
        assert!(error.to_string().contains("property list"), "{error}");
    }
}

#[test]
fn compiler_rejects_an_input_a_project_import_declares() {
    let source = ProjectShaderSource {
        surface: None,
        library_key: format!("project://{SHADER_ID}"),
        virtual_path: "assets/shaders/material.wgsl".into(),
        source: format!("#import \"extra.wgsl\"\n{}", shader_source()),
    };
    let imports = BTreeMap::from([(
        "assets/shaders/extra.wgsl".to_owned(),
        "// extra\n@group(3) @binding(9) var extra: sampler;\n".to_owned(),
    )]);
    let error = compile_material_shader_descriptor(&descriptor(), &source, &imports).unwrap_err();
    assert!(
        matches!(&error, MaterialShaderCompileError::AuthoredInput(authored)
            if authored.name == "extra" && authored.file == "assets/shaders/extra.wgsl" && authored.line == 2),
        "{error:?}"
    );
}

#[test]
fn compiler_rejects_a_property_or_sampler_the_shader_languages_reserve() {
    for (name, language) in [("fn", "WGSL"), ("sampler2D", "GLSL")] {
        let mut property = descriptor();
        property.properties[1].name = name.into();
        let mut sampler = descriptor();
        sampler.samplers[0].name = name.into();
        for descriptor in [property, sampler] {
            let error = compile(&descriptor, shader_source()).unwrap_err().to_string();
            assert!(
                error.contains(&format!("'{name}' is reserved in {language}")),
                "{error}"
            );
        }
    }
}

#[test]
fn ui_material_shader_compiles_with_ui_abi_and_group1_resources() {
    let source = format!(
        r#"#import "{}"

@vertex
fn vs_ui(@builtin(vertex_index) vertex_index: u32) -> AcaciaUIVertexOutput {{
    return acacia_ui_vertex(vertex_index);
}}

@fragment
fn fs_ui(input: AcaciaUIVertexOutput) -> @location(0) vec4<f32> {{
    let texel = textureSample(pattern_texture, pattern_sampler, input.uv);
    let color = mix(material.tint, texel * material.tint, material.mix_amount);
    return acacia_ui_masked_output(input, color);
}}
"#,
        acacia_shader_aot::UI_MATERIAL_SHADER_IMPORT
    );
    let descriptor: MaterialShaderDescriptor = serde_json::from_value(serde_json::json!({
        "schema": acacia_render::material::MATERIAL_SHADER_SCHEMA,
        "shader": SHADER_ID,
        "properties": [
            {
                "kind": "color",
                "name": "tint",
                "default": {"color": {"r": 1.0, "g": 0.25, "b": 0.5, "a": 1.0}}
            },
            { "kind": "float", "name": "mix_amount", "default": {"float": 0.5} },
            {
                "kind": "texture",
                "name": "pattern_texture",
                "sampler": "pattern_sampler",
                "color_space": "srgb",
                "default": {"asset": "00000000-0000-0000-0000-000000000000"}
            }
        ],
        "samplers": [{ "name": "pattern_sampler", "state": {} }],
        "passes": [
            {
                "name": "ui",
                "phase": "ui",
                "vertex_entry": "vs_ui",
                "fragment_entry": "fs_ui"
            }
        ]
    }))
    .unwrap();

    let compiled = compile(&descriptor, source.clone()).unwrap();
    assert_eq!(compiled.uniform_size, 32);
    assert_eq!(compiled.uniform_visibility, acacia_rhi::ShaderStages::FRAGMENT);
    assert_eq!(compiled.render.explicit_passes().unwrap()[0].tag, MaterialPassTag::UI);
    assert!(!compiled.render.explicit_passes().unwrap()[0].depth_write);
    assert_eq!(compiled.properties[2].texture.unwrap().binding, 1);
    assert_eq!(compiled.properties[2].texture.unwrap().sampler_binding, 2);

    let mut depth_write = descriptor.clone();
    let passes = passes_mut(&mut depth_write);
    passes[0].depth_write = Some(true);
    let error = compile(&depth_write, source.clone()).unwrap_err();
    assert!(
        matches!(&error, MaterialShaderCompileError::UIPassDepthWriteUnsupported { .. }),
        "{error:?}"
    );

    let mut mixed = descriptor.clone();
    let passes = passes_mut(&mut mixed);
    passes.push(
        serde_json::from_value(serde_json::json!({
            "name": "opaque",
            "phase": "opaque",
            "vertex_entry": "vs_ui",
            "fragment_entry": "fs_ui"
        }))
        .unwrap(),
    );
    let error = compile(&mixed, source.clone()).unwrap_err();
    assert!(
        matches!(&error, MaterialShaderCompileError::MixedUIAnd3DPasses),
        "{error:?}"
    );

    for render in [
        MaterialShaderRenderDescriptor::Pbr {
            lobes: Default::default(),
        },
        MaterialShaderRenderDescriptor::Unlit,
    ] {
        let mut surface = descriptor.clone();
        surface.render = render;
        let error = compile(&surface, source.clone()).unwrap_err();
        assert!(matches!(error, MaterialShaderCompileError::UISurfaceUnsupported));
        assert!(
            error.to_string().contains("UI materials require explicit passes"),
            "{error}"
        );
    }

    let other_domain = format!("{source}\n#import \"{}\"\n", acacia_shader_aot::SURFACE_SHADER_IMPORT);
    let error = compile(&descriptor, other_domain).unwrap_err();
    assert!(
        matches!(
            &error,
            MaterialShaderCompileError::BindingOutsideMaterialGroup { .. }
                | MaterialShaderCompileError::ReservedAbiBindingMismatch { .. }
        ),
        "{error:?}"
    );
}

#[test]
fn sprite_material_shader_compiles_with_sprite_abi_and_group2_resources() {
    let source = format!(
        r#"#import "{}"

@vertex
fn vs_sprite(input: AcaciaSpriteVertexInput) -> AcaciaSpriteVertexOutput {{
    return acacia_sprite_vertex(input);
}}

@fragment
fn fs_sprite(input: AcaciaSpriteVertexOutput) -> @location(0) vec4<f32> {{
    let texel = acacia_sprite_sample_straight(input, input.uv);
    let swapped = textureSampleLevel(palette_lut, palette_sampler, vec2<f32>(texel.r, material.palette_row), 0.0);
    let color = select(material.outline_color, vec4<f32>(swapped.rgb, texel.a), texel.a > 0.5);
    return acacia_sprite_output(input, color);
}}
"#,
        acacia_shader_aot::SPRITE_MATERIAL_SHADER_IMPORT
    );
    let descriptor: MaterialShaderDescriptor = serde_json::from_value(serde_json::json!({
        "schema": acacia_render::material::MATERIAL_SHADER_SCHEMA,
        "shader": SHADER_ID,
        "properties": [
            {
                "kind": "color",
                "name": "outline_color",
                "default": {"color": {"r": 1.0, "g": 1.0, "b": 0.0, "a": 1.0}}
            },
            { "kind": "float", "name": "palette_row", "default": {"float": 0.5} },
            {
                "kind": "texture",
                "name": "palette_lut",
                "sampler": "palette_sampler",
                "color_space": "srgb",
                "default": {"asset": "00000000-0000-0000-0000-000000000000"}
            }
        ],
        "samplers": [{ "name": "palette_sampler", "state": {} }],
        "passes": [
            {
                "name": "sprite",
                "phase": "sprite",
                "vertex_entry": "vs_sprite",
                "fragment_entry": "fs_sprite",
                "blend": "alpha"
            }
        ]
    }))
    .unwrap();

    let compiled = compile(&descriptor, source.clone()).unwrap();
    assert_eq!(compiled.uniform_size, 32);
    assert_eq!(compiled.uniform_visibility, acacia_rhi::ShaderStages::FRAGMENT);
    let passes = compiled.render.explicit_passes().unwrap();
    assert_eq!(passes[0].tag, MaterialPassTag::SPRITE);
    assert!(!passes[0].depth_write);
    assert_eq!(passes[0].blend, MaterialBlendMode::Alpha);
    assert_eq!(compiled.properties[2].texture.unwrap().binding, 1);
    assert_eq!(compiled.properties[2].texture.unwrap().sampler_binding, 2);

    let mut depth_write = descriptor.clone();
    let acacia_render::material::MaterialShaderRenderDescriptor::Passes { passes } = &mut depth_write.render else {
        panic!("expected explicit passes");
    };
    passes[0].depth_write = Some(true);
    let error = compile(&depth_write, source.clone()).unwrap_err();
    assert!(
        matches!(
            &error,
            MaterialShaderCompileError::SpritePassDepthWriteUnsupported { .. }
        ),
        "{error:?}"
    );

    let mut no_fragment = descriptor.clone();
    let acacia_render::material::MaterialShaderRenderDescriptor::Passes { passes } = &mut no_fragment.render else {
        panic!("expected explicit passes");
    };
    passes[0].fragment_entry = None;
    let error = compile(&no_fragment, source.clone()).unwrap_err();
    assert!(
        matches!(
            &error,
            MaterialShaderCompileError::PassRequiresFragmentEntry { tag, .. } if *tag == MaterialPassTag::SPRITE
        ),
        "{error:?}"
    );

    for other_phase in ["opaque", "ui"] {
        let mut mixed = descriptor.clone();
        let acacia_render::material::MaterialShaderRenderDescriptor::Passes { passes } = &mut mixed.render else {
            panic!("expected explicit passes");
        };
        passes.push(
            serde_json::from_value(serde_json::json!({
                "name": other_phase,
                "phase": other_phase,
                "vertex_entry": "vs_sprite",
                "fragment_entry": "fs_sprite"
            }))
            .unwrap(),
        );
        let error = compile(&mixed, source.clone()).unwrap_err();
        assert!(
            matches!(&error, MaterialShaderCompileError::MixedSpritePasses),
            "mixing sprite and {other_phase}: {error:?}"
        );
    }

    let other_domain = format!("{source}\n#import \"{}\"\n", acacia_shader_aot::SURFACE_SHADER_IMPORT);
    let error = compile(&descriptor, other_domain).unwrap_err();
    assert!(
        matches!(
            &error,
            MaterialShaderCompileError::BindingOutsideMaterialGroup { .. }
                | MaterialShaderCompileError::ReservedAbiBindingMismatch { .. }
        ),
        "{error:?}"
    );
}

fn public_shader_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            public_shader_files(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "wgsl") {
            out.push(path);
        }
    }
}

#[test]
fn every_public_shader_include_passes_the_reserved_binding_check() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders/public");
    let mut files = Vec::new();
    public_shader_files(&root, &mut files);
    assert!(!files.is_empty(), "no public shaders under {}", root.display());

    for file in files {
        let relative = file.strip_prefix(&root).unwrap().to_str().unwrap().replace('\\', "/");
        let tag = match relative.split('/').next().unwrap() {
            "render" => "opaque",
            "render2d" => "sprite",
            "ui" => "ui",
            other => panic!("public shader directory '{other}' has no material domain; classify it in this test"),
        };
        let source = format!(
            concat!(
                "#import \"@acacia/{}\"\n",
                "@vertex\nfn vs_probe() -> @builtin(position) vec4<f32> {{ return vec4<f32>(0.0); }}\n",
                "@fragment\nfn fs_probe() -> @location(0) vec4<f32> {{ return vec4<f32>(0.0); }}\n",
            ),
            relative
        );
        let descriptor: MaterialShaderDescriptor = serde_json::from_value(serde_json::json!({
            "schema": acacia_render::material::MATERIAL_SHADER_SCHEMA,
            "shader": SHADER_ID,
            "properties": [],
            "samplers": [],
            "passes": [{
                "name": "probe",
                "phase": tag,
                "vertex_entry": "vs_probe",
                "fragment_entry": "fs_probe"
            }]
        }))
        .unwrap();
        if let Err(error) = compile(&descriptor, source) {
            panic!("public shader '{relative}' fails the material shader check: {error}");
        }
    }
}

mod surface;

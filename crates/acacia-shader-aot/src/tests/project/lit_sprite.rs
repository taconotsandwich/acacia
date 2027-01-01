use crate::project::{ProjectShaderSource, SPRITE_MATERIAL_SHADER_IMPORT, compose_project_shader};

const VERTEX: &str = "
@vertex
fn vs_main(input: AcaciaSpriteVertexInput) -> AcaciaSpriteVertexOutput {
    return acacia_sprite_vertex(input);
}
";

fn composed(body: &str) -> String {
    let shader = ProjectShaderSource {
        surface: None,
        library_key: "project://sprite".to_string(),
        virtual_path: "assets/shaders/sprite.wgsl".to_string(),
        source: format!("#import \"{SPRITE_MATERIAL_SHADER_IMPORT}\"\n{VERTEX}{body}"),
    };
    compose_project_shader(&shader, &Default::default())
        .unwrap_or_else(|error| panic!("{error}"))
        .wgsl
}

fn fragment_entries(wgsl: &str) -> Vec<String> {
    naga::front::wgsl::parse_str(wgsl)
        .unwrap()
        .entry_points
        .into_iter()
        .filter(|entry| entry.stage == naga::ShaderStage::Fragment)
        .map(|entry| entry.name)
        .collect()
}

/// The text of the function `name`, up to the brace that ends it.
fn function<'a>(wgsl: &'a str, name: &str) -> &'a str {
    let start = wgsl.find(&format!("fn {name}(")).unwrap_or_else(|| panic!("{name}"));
    &wgsl[start..start + wgsl[start..].find("\n}").unwrap()]
}

#[test]
fn a_color_shader_gets_a_flat_normal_and_its_sort_layer() {
    let wgsl = composed(
        "@fragment
fn fs_main(input: AcaciaSpriteVertexOutput) -> @location(0) vec4<f32> {
    return input.tint;
}
",
    );
    assert_eq!(
        fragment_entries(&wgsl),
        [
            "fs_main",
            "acacia_lit_every_fs_main",
            "acacia_lit_alpha_fs_main",
            "acacia_lit_premultiplied_fs_main"
        ]
    );
    let every = function(&wgsl, "acacia_lit_every_fs_main");
    assert!(every.contains("input.flags >> 24u"), "{every}");
    assert!(every.contains("vec3<f32>(0.0, 0.0, 1.0)"), "{every}");
    assert!(
        !every.contains("discard"),
        "an opaque pass draws each fragment: {every}"
    );
    let alpha = function(&wgsl, "acacia_lit_alpha_fs_main");
    assert!(alpha.contains("if (acacia_color.a <= 0.0) {"), "{alpha}");
    let premultiplied = function(&wgsl, "acacia_lit_premultiplied_fs_main");
    assert!(
        premultiplied.contains("all(acacia_color.rgb <= vec3<f32>(0.0))"),
        "{premultiplied}"
    );
}

#[test]
fn a_normal_the_shader_gives_is_kept() {
    let wgsl = composed(
        "struct Drawn {
    @location(1) facing: vec4<f32>,
    @location(0) shade: vec4<f32>,
};
@fragment
fn fs_main(input: AcaciaSpriteVertexOutput) -> Drawn {
    return Drawn(vec4<f32>(1.0, 0.0, 0.0, 0.0), input.tint);
}
",
    );
    let lit = function(&wgsl, "acacia_lit_alpha_fs_main");
    assert!(lit.contains("let acacia_color = acacia_drawn.shade;"), "{lit}");
    assert!(
        lit.contains("vec4<f32>(acacia_drawn.facing.xyz, acacia_sort_layer)"),
        "{lit}"
    );
}

/// Comments, attributes with arguments, a type with a comma and a second
/// entry point, all in forms WGSL allows, stay as they were written.
#[test]
fn every_way_to_write_an_entry_point_is_read() {
    let wgsl = composed(
        "/* @fragment fn fs_main(/* nested */) { */
@diagnostic(off, derivative_uniformity) // fn fs_main(
@ fragment
fn  fs_main (
    @builtin(front_facing) front: bool, // the side
    in: AcaciaSpriteVertexOutput,
) -> /* color */ @location( 0 ) vec4f {
    if (!front) { discard; }
    return textureSample(acacia_sprite_texture, acacia_sprite_sampler, in.uv);
}
@fragment fn fs_main2(@builtin(front_facing) front: bool, in: AcaciaSpriteVertexOutput) -> @location(0) vec4<f32> {
    return in.tint * select(0.5, 1.0, front);
}
",
    );
    assert_eq!(fragment_entries(&wgsl).len(), 8);
    let module = naga::front::wgsl::parse_str(&wgsl).unwrap();
    let lit = module
        .entry_points
        .iter()
        .find(|entry| entry.name == "acacia_lit_alpha_fs_main")
        .unwrap();
    assert_eq!(lit.function.arguments.len(), 2);
    assert!(wgsl.contains("@diagnostic(off, derivative_uniformity)\nfn acacia_drawn_fs_main("));
    assert!(function(&wgsl, "acacia_lit_alpha_fs_main2").contains("acacia_drawn_fs_main2(front, in)"));
}

/// The sort layer reaches a fragment only in the public vertex output, and an
/// output beside the color and the normal has no place in the lit targets.
#[test]
fn a_shader_the_lit_targets_cannot_take_stays_as_it_is() {
    for body in [
        "@fragment
fn fs_main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(uv, 0.0, 1.0);
}
",
        "struct Drawn {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};
@fragment
fn fs_main(input: AcaciaSpriteVertexOutput) -> Drawn {
    return Drawn(input.tint, 0.5);
}
",
        "@fragment
fn fs_main(input: AcaciaSpriteVertexOutput) {
}
",
    ] {
        assert_eq!(fragment_entries(&composed(body)), ["fs_main"], "{body}");
    }
}

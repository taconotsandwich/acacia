use std::collections::BTreeSet;

use super::*;
use crate::{InMemorySourceProvider, preprocess, validate_composed_wgsl};

fn output(source: &str) -> PreprocessOutput {
    let mut provider = InMemorySourceProvider::new();
    provider.insert("shared.wgsl", "var<storage, read> seeds: array<u32>;\n");
    provider.insert(
        "@acacia/clock.wgsl",
        "@group(0) @binding(1)\nvar<uniform> clock: vec4<f32>;\n",
    );
    provider.insert(
        "authored.wgsl",
        "\n@group(0) @binding(3) var<uniform> wind: vec4<f32>;\n",
    );
    preprocess("root.wgsl", source, &BTreeSet::new(), &provider).unwrap()
}

fn number(output: &mut PreprocessOutput) -> Result<(), AuthoredComputeBinding> {
    number_compute_inputs(output, |file| file.starts_with("@acacia/"))
}

/// Each resource of `wgsl` that has a binding, with its group and number.
fn bindings(wgsl: &str) -> Vec<(String, u32, u32)> {
    let module = naga::front::wgsl::parse_str(wgsl).unwrap();
    let mut bindings: Vec<_> = module
        .global_variables
        .iter()
        .filter_map(|(_, variable)| {
            let binding = variable.binding?;
            Some((variable.name.clone()?, binding.group, binding.binding))
        })
        .collect();
    bindings.sort_by_key(|&(_, group, binding)| (group, binding));
    bindings
}

fn named(names: &[(&str, u32, u32)]) -> Vec<(String, u32, u32)> {
    names
        .iter()
        .map(|&(name, group, binding)| (name.to_string(), group, binding))
        .collect()
}

#[test]
fn a_compute_shader_gets_its_inputs_numbered_in_source_order() {
    let mut output = output(
        "#import \"shared.wgsl\"\n\
         // var<uniform> commented: f32;\n\
         struct Params { speed: f32, count: u32 }\n\
         var<workgroup> total: atomic<u32>;\n\
         var<storage, read_write> particles: array<vec4<f32>>; var source: texture_2d<f32>;\n\
         var picture: texture_storage_2d<rgba16float, write>;\n\
         var<private> scratch: f32;\n\
         var<uniform> params: Params;\n\
         @compute @workgroup_size(1) fn move_all() {\n\
         particles[seeds[0]].x = params.speed;\n\
         textureStore(picture, vec2(0), textureLoad(source, vec2(0), 0));\n\
         }\n",
    );
    let lines = output.wgsl.lines().count();
    number(&mut output).unwrap();

    assert_eq!(
        bindings(&output.wgsl),
        named(&[
            ("seeds", 0, 0),
            ("particles", 0, 1),
            ("source", 0, 2),
            ("picture", 0, 3),
            ("params", 0, 4),
        ])
    );
    assert_eq!(output.wgsl.lines().count(), lines);
    assert!(output.wgsl.contains("// var<uniform> commented: f32;"));
    validate_composed_wgsl(&output.wgsl).unwrap();
}

#[test]
fn a_compute_shader_refuses_authored_numbers_and_names_their_line() {
    let kernel = "@compute @workgroup_size(1) fn main() { _ = wind.x; }\n";
    let mut imported = output(&format!("#import \"authored.wgsl\"\n{kernel}"));
    assert_eq!(
        number(&mut imported),
        Err(AuthoredComputeBinding {
            name: "wind".to_string(),
            file: "authored.wgsl".to_string(),
            line: 2,
        })
    );

    let mut own = output(&format!(
        "\n\n@group(0) @binding(0)\nvar<uniform> wind: vec4<f32>;\n{kernel}"
    ));
    let error = number(&mut own).unwrap_err();
    assert_eq!((error.file.as_str(), error.line), ("root.wgsl", 4));
}

#[test]
fn inputs_keep_clear_of_the_numbers_of_engine_files() {
    let mut output = output(
        "#import \"@acacia/clock.wgsl\"\n\
         var<storage, read_write> first: array<f32>;\n\
         var<storage, read_write> second: array<f32>;\n\
         @compute @workgroup_size(1) fn main() { first[0] = second[0]; }\n",
    );
    number(&mut output).unwrap();
    assert_eq!(
        bindings(&output.wgsl),
        named(&[("first", 0, 0), ("clock", 0, 1), ("second", 0, 2)])
    );
}

#[test]
fn a_file_without_entry_points_is_numbered_around_what_it_has() {
    let mut output = output(
        "@group(0) @binding(0) var<uniform> authored: vec4<f32>;\n\
         @group(2) @binding(1) var<uniform> material: vec4<f32>;\n\
         var<storage, read> seeds: array<u32>;\n\
         fn seed(index: u32) -> u32 { return seeds[index]; }\n",
    );
    number(&mut output).unwrap();
    assert_eq!(
        bindings(&output.wgsl),
        named(&[("authored", 0, 0), ("seeds", 0, 1), ("material", 2, 1)])
    );
}

#[test]
fn other_shaders_and_broken_ones_stay_as_they_are() {
    for source in [
        "var<uniform> tint: vec4<f32>;\n@fragment fn fs_main() -> @location(0) vec4<f32> { return tint; }\n",
        "var<uniform> tint: vec4<f32>;\nfn oops( -> f32 {}\n",
    ] {
        let mut output = output(source);
        let before = output.wgsl.clone();
        number(&mut output).unwrap();
        assert_eq!(output.wgsl, before);
    }
}

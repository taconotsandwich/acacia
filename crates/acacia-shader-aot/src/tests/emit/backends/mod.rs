use super::*;

#[test]
fn metal_texture_slots_follow_binding_order_independently_of_other_resources() {
    let (module, _) = parse_and_validate(
        r#"
@group(1) @binding(0) var later: texture_3d<f32>;
@group(0) @binding(1) var first: texture_2d<f32>;
@group(0) @binding(0) var samp: sampler;
@group(0) @binding(2) var<uniform> parameters: vec4<f32>;
@compute @workgroup_size(1) fn main() {}
"#,
    )
    .unwrap();
    let resources = assign_msl_resource_slots(&module).unwrap();
    let binding = |group, binding| naga::ResourceBinding { group, binding };
    assert_eq!(resources.resources[&binding(0, 1)].texture, Some(0));
    assert_eq!(resources.resources[&binding(1, 0)].texture, Some(1));
    assert_eq!(resources.resources[&binding(0, 2)].buffer, Some(0));
    assert_eq!(
        resources.resources[&binding(0, 0)].sampler,
        Some(naga::back::msl::BindSamplerTarget::Resource(0))
    );
    assert_eq!(resources.sizes_buffer, Some(1));
}

#[test]
fn capability_insertion_is_idempotent_and_handles_the_end_of_the_section() {
    let mut words = vec![0x0723_0203, 0x0001_0300, 0, 1, 0];
    assert!(!has_spirv_capability(&words, spirv::Capability::Shader).unwrap());
    ensure_spirv_capability(&mut words, spirv::Capability::Shader).unwrap();
    let once = words.clone();
    ensure_spirv_capability(&mut words, spirv::Capability::Shader).unwrap();
    assert_eq!(words, once);
    assert!(has_spirv_capability(&words, spirv::Capability::Shader).unwrap());
    assert!(!has_spirv_capability(&words, spirv::Capability::Float64).unwrap());
}

#[test]
fn a_new_spirv_extension_encodes_its_full_string_and_word_count_once() {
    let mut words = vec![0x0723_0203, 0x0001_0300, 0, 1, 0];
    ensure_spirv_capability(&mut words, spirv::Capability::Shader).unwrap();
    let extension = "SPV_KHR_non_semantic_info";
    ensure_spirv_extension(&mut words, extension).unwrap();
    let parsed = rspirv::dr::load_words(&words).unwrap();
    assert_eq!(parsed.capabilities.len(), 1);
    assert_eq!(parsed.extensions.len(), 1);
    assert_eq!(
        parsed.extensions[0].operands,
        [rspirv::dr::Operand::LiteralString(extension.to_owned())]
    );
    let once = words.clone();
    ensure_spirv_extension(&mut words, extension).unwrap();
    assert_eq!(words, once);
}

fn words(bytes: &[u8]) -> Vec<u32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&word| u32::from_le_bytes(word))
        .collect()
}

fn declarations(words: &[u32]) -> Vec<spirv::Capability> {
    let mut declarations = Vec::new();
    let mut index = 5;
    while index < words.len() {
        let instruction = words[index];
        let word_count = usize::from((instruction >> 16) as u16);
        if instruction & 0xffff == spirv::Op::Capability as u32 {
            declarations.push(spirv::Capability::from_u32(words[index + 1]).unwrap());
        }
        index += word_count;
    }
    declarations
}

fn opcodes(words: &[u32]) -> Vec<u32> {
    let mut opcodes = Vec::new();
    let mut index = 5;
    while index < words.len() {
        let instruction = words[index];
        opcodes.push(instruction & 0xffff);
        index += usize::from((instruction >> 16) as u16);
    }
    opcodes
}

#[test]
fn spirv_declares_runtime_arrays_and_polyfills_f16_io() {
    let source = r#"enable f16;
enable wgpu_binding_array;

@group(0) @binding(0)
var textures: binding_array<texture_2d<f32>>;
@group(0) @binding(1)
var texture_sampler: sampler;

@fragment
fn main(
    @builtin(position) position: vec4<f32>,
    @location(0) value: f16,
) -> @location(0) vec4<f32> {
    return textureSample(
        textures[u32(position.x)],
        texture_sampler,
        vec2<f32>(f32(value)),
    );
}
"#;
    let (module, info) = parse_and_validate(source).unwrap();
    let bytes = emit_spirv(&module, &info).unwrap().bytes;
    let words = words(&bytes);
    let declarations = declarations(&words);
    let opcodes = opcodes(&words);

    assert!(!declarations.contains(&spirv::Capability::StorageInputOutput16));
    assert!(declarations.contains(&spirv::Capability::RuntimeDescriptorArray));
    assert!(declarations.contains(&spirv::Capability::SampledImageArrayNonUniformIndexing));
    assert!(opcodes.contains(&(spirv::Op::TypeRuntimeArray as u32)));
    assert!(
        spirv_extensions(&words)
            .iter()
            .any(|i| i == "SPV_EXT_descriptor_indexing")
    );

    let options = naga::front::spv::Options {
        adjust_coordinate_space: false,
        strict_capabilities: false,
        ..Default::default()
    };
    let parsed = naga::front::spv::parse_u8_slice(&bytes, &options).unwrap();
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&parsed)
        .unwrap();
}

#[test]
fn spirv_emits_point_size_for_vertex_entry_points() {
    let source = r#"struct VertexOutput {
    @builtin(position) position: vec4<f32>,
}

@vertex
fn main() -> VertexOutput {
    var output: VertexOutput;
    output.position = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    return output;
}
"#;
    let (module, info) = parse_and_validate(source).unwrap();
    let bytes = emit_spirv(&module, &info).unwrap().bytes;
    let options = naga::front::spv::Options {
        adjust_coordinate_space: false,
        strict_capabilities: false,
        ..Default::default()
    };
    let parsed = naga::front::spv::parse_u8_slice(&bytes, &options).unwrap();
    let result = parsed.entry_points[0].function.result.as_ref().unwrap();
    let has_point_size = match &parsed.types[result.ty].inner {
        naga::TypeInner::Struct { members, .. } => members
            .iter()
            .any(|member| member.binding == Some(naga::Binding::BuiltIn(naga::BuiltIn::PointSize))),
        _ => result.binding == Some(naga::Binding::BuiltIn(naga::BuiltIn::PointSize)),
    };
    assert!(has_point_size);
}

#[test]
fn spirv_only_declares_used_non_uniform_capabilities() {
    let source = r#"enable wgpu_binding_array;

struct Params {
    value: vec4<f32>,
}

@group(0) @binding(0)
var textures: binding_array<texture_2d<f32>>;
@group(0) @binding(1)
var texture_sampler: sampler;
@group(0) @binding(2)
var<uniform> params: binding_array<Params, 4>;

@fragment
fn main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    return textureSample(
        textures[u32(position.x)],
        texture_sampler,
        vec2<f32>(0.5),
    ) + params[0].value;
}
"#;
    let (module, info) = parse_and_validate(source).unwrap();
    let bytes = emit_spirv(&module, &info).unwrap().bytes;
    let declarations = declarations(&words(&bytes));

    assert!(declarations.contains(&spirv::Capability::SampledImageArrayNonUniformIndexing));
    assert!(!declarations.contains(&spirv::Capability::UniformBufferArrayNonUniformIndexing));
}

#[test]
fn spirv_restricts_buffer_accesses() {
    assert_eq!(spv_bounds_checks().buffer, naga::proc::BoundsCheckPolicy::Restrict);
}

fn spirv_extensions(words: &[u32]) -> Vec<String> {
    let mut extensions = Vec::new();
    let mut index = SPIRV_HEADER_WORDS;
    while index < words.len() {
        let end = instruction_end(words, index).unwrap();
        if words[index] & 0xffff == spirv::Op::Extension as u32 {
            extensions.push(spirv_string(&words[index + 1..end]).unwrap());
        }
        index = end;
    }
    extensions
}
fn parsed_spirv(source: &str) -> rspirv::dr::Module {
    let (module, info) = parse_and_validate(source).unwrap();
    let emission = emit_spirv(&module, &info).unwrap();
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&emission.reflection_module)
        .unwrap();
    let bytes = emission.bytes;
    let mut emitted = words(&bytes);
    let expected = emitted.clone();
    vulkan_spirv::legalize(&mut emitted).unwrap();
    assert_eq!(emitted, expected, "legal emission must be stable");
    rspirv::dr::load_words(emitted).unwrap()
}

#[test]
fn spirv_sample_mask_uses_one_word_arrays_for_both_directions() {
    use rspirv::dr::Operand;
    use spirv::{BuiltIn, Decoration, Op, StorageClass};

    let module = parsed_spirv(
        r#"
struct Output { @location(0) color: vec4<f32>, @builtin(sample_mask) mask: u32 }
@fragment fn main(@builtin(sample_mask) mask: u32) -> Output {
    return Output(vec4<f32>(1.0), mask & 0x5u);
}
"#,
    );
    let definitions: std::collections::BTreeMap<_, _> = module
        .types_global_values
        .iter()
        .filter_map(|item| item.result_id.map(|id| (id, item)))
        .collect();
    let masks: Vec<_> = module
        .annotations
        .iter()
        .filter_map(|item| match item.operands.as_slice() {
            [
                Operand::IdRef(id),
                Operand::Decoration(Decoration::BuiltIn),
                Operand::BuiltIn(BuiltIn::SampleMask),
            ] => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(masks.len(), 2, "input and output masks must remain present");
    let mut classes = Vec::new();
    for id in &masks {
        let variable = definitions[id];
        let pointer = definitions[&variable.result_type.unwrap()];
        assert_eq!(pointer.class.opcode, Op::TypePointer);
        classes.push(pointer.operands[0].unwrap_storage_class());
        let array_id = pointer.operands[1].unwrap_id_ref();
        let array = definitions[&array_id];
        assert_eq!(array.class.opcode, Op::TypeArray);
        let scalar = definitions[&array.operands[0].unwrap_id_ref()];
        assert_eq!(scalar.class.opcode, Op::TypeInt);
        assert_eq!(scalar.operands[0], Operand::LiteralBit32(32));
        let length = definitions[&array.operands[1].unwrap_id_ref()];
        assert_eq!(length.operands, [Operand::LiteralBit32(1)]);
        if let Some(initializer) = variable.operands.get(1) {
            assert_eq!(definitions[&initializer.unwrap_id_ref()].result_type, Some(array_id),);
        }
    }
    assert!(classes.contains(&StorageClass::Input));
    assert!(classes.contains(&StorageClass::Output));
    for function in &module.functions {
        for block in &function.blocks {
            for item in &block.instructions {
                if matches!(item.class.opcode, Op::Load | Op::Store) {
                    assert!(
                        !masks.contains(&item.operands[0].unwrap_id_ref()),
                        "mask reads and writes must access array element zero",
                    );
                }
            }
        }
    }
}

#[test]
fn spirv_workgroup_aggregates_keep_storage_layout_separate() {
    use rspirv::{binary::Assemble, dr::Operand};
    use spirv::{Decoration, Op, StorageClass};

    let module = parsed_spirv(
        r#"
struct Item { matrix: mat3x3<f32>, values: array<array<vec3<f32>, 9>, 4> }
@group(0) @binding(0) var<storage, read_write> data: Item;
var<workgroup> workgroup_data: Item;
@compute @workgroup_size(1) fn main() {
    workgroup_data = data;
    workgroupBarrier();
    data = workgroup_data;
}
"#,
    );
    let definitions: std::collections::BTreeMap<_, _> = module
        .types_global_values
        .iter()
        .filter_map(|item| item.result_id.map(|id| (id, item)))
        .collect();
    let mut pending = Vec::new();
    for item in &module.types_global_values {
        if item.class.opcode == Op::TypePointer && item.operands[0] == Operand::StorageClass(StorageClass::Workgroup) {
            pending.push(item.operands[1].unwrap_id_ref());
        }
    }
    assert!(!pending.is_empty());
    let mut workgroup_types = std::collections::BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !workgroup_types.insert(id) {
            continue;
        }
        let item = definitions[&id];
        match item.class.opcode {
            Op::TypeArray => pending.push(item.operands[0].unwrap_id_ref()),
            Op::TypeStruct => pending.extend(item.operands.iter().map(Operand::unwrap_id_ref)),
            _ => {}
        }
    }
    let mut storage_stride = false;
    let mut storage_offset = false;
    let mut storage_matrix_stride = false;
    for item in &module.annotations {
        let explicit = item.operands.iter().any(|operand| {
            matches!(
                operand,
                Operand::Decoration(
                    Decoration::ArrayStride
                        | Decoration::Offset
                        | Decoration::MatrixStride
                        | Decoration::RowMajor
                        | Decoration::ColMajor
                        | Decoration::Block
                        | Decoration::BufferBlock
                )
            )
        });
        if explicit {
            let decorated = item.operands[0].unwrap_id_ref();
            assert!(
                !workgroup_types.contains(&decorated),
                "Workgroup type {decorated} must have implicit layout"
            );
        }
        storage_stride |= item.operands.contains(&Operand::Decoration(Decoration::ArrayStride));
        storage_offset |= item.operands.contains(&Operand::Decoration(Decoration::Offset));
        storage_matrix_stride |= item.operands.contains(&Operand::Decoration(Decoration::MatrixStride));
    }
    assert!(
        storage_stride && storage_offset && storage_matrix_stride,
        "storage arrays and matrices must retain their explicit layout"
    );

    let bytes: Vec<_> = module.assemble().iter().flat_map(|word| word.to_le_bytes()).collect();
    let parsed = naga::front::spv::parse_u8_slice(
        &bytes,
        &naga::front::spv::Options {
            adjust_coordinate_space: false,
            strict_capabilities: false,
            ..Default::default()
        },
    )
    .unwrap();
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&parsed)
        .unwrap();
}

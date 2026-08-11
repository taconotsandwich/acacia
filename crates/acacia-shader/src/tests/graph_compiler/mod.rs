use naga::{Binding, Expression, Function, Handle, Literal, Module, ResourceBinding, Statement, TypeInner, VectorSize};

use super::*;

/// Stand-ins for the shared modules generated graphs import. They hold only
/// what the graphs below reach, so these tests judge the emitter's WGSL.
const IMPORT_STAND_INS: [(&str, &str); 4] = [
    (
        "shaders/common/uniforms.wgsl",
        concat!(
            "struct CameraUniforms {\n",
            "    pre_exposure: f32,\n",
            "};\n",
            "@group(0) @binding(0) var<uniform> camera: CameraUniforms;\n",
        ),
    ),
    (
        "shaders/common/vertex.wgsl",
        concat!(
            "struct VertexOutput {\n",
            "    @builtin(position) clip_position: vec4<f32>,\n",
            "    @location(1) world_normal: vec3<f32>,\n",
            "    @location(9) lightmap_uv: vec2<f32>,\n",
            "    @location(10) @interpolate(flat) gi_index: u32,\n",
            "};\n",
        ),
    ),
    (
        "shaders/common/gbuffer_output.wgsl",
        concat!(
            "struct GBufferOutput {\n",
            "    @location(0) albedo: vec4<u32>,\n",
            "    @location(1) normal: vec4<u32>,\n",
            "    @location(2) metallic_roughness: vec2<u32>,\n",
            "    @location(3) emissive: vec4<f32>,\n",
            "    @location(4) model: vec4<u32>,\n",
            "};\n",
        ),
    ),
    (
        "shaders/pbr/gbuffer_encode.wgsl",
        concat!(
            "const GBUFFER_MODEL_STANDARD: vec4<u32> = vec4<u32>(0u);\n",
            "fn encode_dielectric_f0(f0: f32) -> f32 { return f0; }\n",
            "fn gbuffer_pack_albedo(color: vec4<f32>, gi: u32) -> vec4<u32> { return vec4<u32>(gi); }\n",
            "fn gbuffer_pack_normal(normal: vec3<f32>, uv: vec2<f32>) -> vec4<u32> { return vec4<u32>(0u); }\n",
            "fn gbuffer_pack_mr(mr: vec2<f32>, occlusion: f32) -> vec2<u32> { return vec2<u32>(0u); }\n",
        ),
    ),
];

fn node(id: NodeId, kind: NodeKind) -> NodeIR {
    NodeIR { id, kind }
}

fn edge(source_node: NodeId, target_node: NodeId, target_port: u32) -> EdgeIR {
    EdgeIR {
        source_node,
        source_port: 0,
        target_node,
        target_port,
    }
}

fn graph(master_type: MasterType, nodes: Vec<NodeIR>, edges: Vec<EdgeIR>) -> GraphIR {
    GraphIR {
        name: "CompilerSeam".into(),
        master_type,
        nodes,
        edges,
        properties: vec![],
    }
}

#[test]
fn emits_naga_valid_unlit_and_pbr_outputs() {
    let unlit = graph(
        MasterType::Unlit,
        vec![
            node(1, NodeKind::ConstVec4([0.2, 0.4, 0.6, 1.0])),
            node(100, NodeKind::Master),
        ],
        vec![edge(1, 100, 0)],
    );
    let unlit = emitted_module(&unlit);
    let result = fragment_result(&unlit);
    assert_eq!(
        unlit.types[result.ty].inner,
        TypeInner::Vector {
            size: VectorSize::Quad,
            scalar: naga::Scalar::F32
        }
    );
    assert!(
        matches!(result.binding, Some(Binding::Location { location: 0, .. })),
        "{:?}",
        result.binding
    );

    let pbr = graph(
        MasterType::Pbr,
        vec![
            node(1, NodeKind::ConstVec3([0.2, 0.4, 0.6])),
            node(2, NodeKind::ConstFloat(0.75)),
            node(100, NodeKind::Master),
        ],
        vec![edge(1, 100, 0), edge(2, 100, 3)],
    );
    let pbr = emitted_module(&pbr);
    let result = fragment_result(&pbr);
    let TypeInner::Struct { members, .. } = &pbr.types[result.ty].inner else {
        panic!(
            "the PBR fragment returns {:?}, not the G-buffer struct",
            pbr.types[result.ty].inner
        );
    };
    assert_eq!(pbr.types[result.ty].name.as_deref(), Some("GBufferOutput"));
    assert!(
        members
            .iter()
            .any(|member| member.name.as_deref() == Some("metallic_roughness"))
    );
}

#[test]
fn lowering_is_stable_across_ir_declaration_order() {
    let nodes = vec![
        node(1, NodeKind::ConstFloat(0.25)),
        node(2, NodeKind::ConstFloat(0.5)),
        node(3, NodeKind::Add),
        node(100, NodeKind::Master),
    ];
    let edges = vec![edge(1, 3, 0), edge(2, 3, 1), edge(3, 100, 0)];
    let ordered = graph(MasterType::Unlit, nodes.clone(), edges.clone());
    let shuffled = graph(
        MasterType::Unlit,
        nodes.into_iter().rev().collect(),
        edges.into_iter().rev().collect(),
    );

    let (a_wgsl, a_layout, a_warnings) = lowered(&ordered);
    let (b_wgsl, b_layout, b_warnings) = lowered(&shuffled);

    assert_eq!(a_wgsl, b_wgsl);
    assert_eq!(a_layout, b_layout);
    assert_eq!(a_warnings, b_warnings);
}

/// Lowers `graph` through the sort and the emitter.
fn lowered(graph: &GraphIR) -> (String, layout::GraphMaterialLayout, Vec<String>) {
    let master = graph
        .nodes
        .iter()
        .find(|node| matches!(node.kind, NodeKind::Master))
        .expect("the graph has a master")
        .id;
    let order = sort::topological_sort(graph).expect("the graph sorts");
    emit::emit(graph, master, &order).expect("the graph lowers")
}

/// The result `fs_main` returns.
fn fragment_result(module: &Module) -> &naga::FunctionResult {
    module
        .entry_points
        .iter()
        .find(|entry| entry.name == "fs_main")
        .expect("the module has the fragment entry point")
        .function
        .result
        .as_ref()
        .expect("fs_main returns a value")
}

/// Lowers `graph` through the emitter, resolves its imports against the
/// stand-ins and returns the module naga parsed and validated.
fn emitted_module(graph: &GraphIR) -> Module {
    let (wgsl, _, _) = lowered(graph);
    let mut provider = InMemorySourceProvider::new();
    for (path, source) in IMPORT_STAND_INS {
        provider.insert(path, source);
    }
    let resolved = preprocess(GENERATED_ROOT_PATH, &wgsl, &BTreeSet::new(), &provider).expect("the imports resolve");
    let module = naga::front::wgsl::parse_str(&resolved.wgsl).expect("the emitted WGSL parses");
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("the emitted module validates");
    module
}

/// Evaluates the value `fs_main` returns from the module's own expressions.
/// The graphs that use it feed the master from constants only.
fn fragment_output(module: &Module) -> Vec<f32> {
    let entry = module
        .entry_points
        .iter()
        .find(|entry| entry.name == "fs_main")
        .expect("the module has the fragment entry point");
    let value = entry
        .function
        .body
        .iter()
        .find_map(|statement| match statement {
            Statement::Return { value } => *value,
            _ => None,
        })
        .expect("fs_main returns a value");
    evaluate(&entry.function, value)
}

fn evaluate(function: &Function, expression: Handle<Expression>) -> Vec<f32> {
    match &function.expressions[expression] {
        Expression::Literal(Literal::F32(value)) => vec![*value],
        Expression::Compose { components, .. } => components
            .iter()
            .flat_map(|component| evaluate(function, *component))
            .collect(),
        Expression::Swizzle { size, vector, pattern } => {
            let source = evaluate(function, *vector);
            pattern[..*size as usize]
                .iter()
                .map(|component| source[*component as usize])
                .collect()
        }
        other => panic!("fs_main's value depends on {other:?}, not only on constants"),
    }
}

/// The type of one member of the material uniform block at group 3, binding 0.
fn material_member<'m>(module: &'m Module, name: &str) -> &'m TypeInner {
    let material = ResourceBinding { group: 3, binding: 0 };
    let block = module
        .global_variables
        .iter()
        .find(|(_, variable)| variable.binding.as_ref() == Some(&material))
        .map(|(_, variable)| &module.types[variable.ty].inner)
        .expect("the module binds the material uniform block");
    let TypeInner::Struct { members, .. } = block else {
        panic!("the material uniform block is {block:?}, not a struct");
    };
    let member = members
        .iter()
        .find(|member| member.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("the material uniform block has no {name}"));
    &module.types[member.ty].inner
}

#[test]
fn a_three_channel_swizzle_widens_back_to_an_opaque_color() {
    let swizzled = graph(
        MasterType::Unlit,
        vec![
            node(1, NodeKind::ConstVec4([0.2, 0.4, 0.6, 0.5])),
            node(2, NodeKind::Swizzle("xyz".into())),
            node(100, NodeKind::Master),
        ],
        vec![edge(1, 2, 0), edge(2, 100, 0)],
    );
    assert_eq!(fragment_output(&emitted_module(&swizzled)), [0.2, 0.4, 0.6, 1.0]);
}

#[test]
fn an_int_property_is_declared_as_a_signed_uniform() {
    let mut with_count = graph(MasterType::Unlit, vec![node(100, NodeKind::Master)], vec![]);
    with_count.properties = vec![PropertyIR {
        name: "Count".into(),
        port_type: PortType::Int,
        default_value: None,
    }];
    assert_eq!(
        material_member(&emitted_module(&with_count), "Count"),
        &TypeInner::Scalar(naga::Scalar::I32)
    );
}

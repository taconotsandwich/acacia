use naga::{
    BinaryOperator, Binding, Block, BuiltIn, EntryPoint, Expression, Function, Handle, Literal, Module,
    ResourceBinding, Statement, TypeInner, UnaryOperator, VectorSize,
};

use super::*;

/// Stand-ins for the shared modules generated graphs import. They hold only
/// what the graphs below reach, so these tests judge the emitter's WGSL.
/// Vertex media hands its color back unchanged, as it does without fog.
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
            "fn apply_vertex_media(in: VertexOutput, color: vec4<f32>) -> vec4<f32> {\n",
            "    return color;\n",
            "}\n",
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
    assert!(
        flips_the_normal_of_a_back_face(&fragment_entry(&pbr).function),
        "the PBR fragment writes one normal for both faces"
    );
}

#[test]
fn emits_alpha_cutoff_uniform_and_discard_for_every_master() {
    for (master, alpha_port) in [(MasterType::Unlit, 1), (MasterType::Pbr, 6)] {
        let graph = graph(
            master,
            vec![node(1, NodeKind::ConstFloat(0.25)), node(100, NodeKind::Master)],
            vec![edge(1, 100, alpha_port)],
        );
        let (_, layout, _) = lowered(&graph);
        assert_eq!(layout.alpha_cutoff_offset, 0, "{master:?}");

        let module = emitted_module(&graph);
        assert!(module.overrides.is_empty(), "{master:?}");
        assert_eq!(
            material_member(&module, "alpha_cutoff"),
            &TypeInner::Scalar(naga::Scalar::F32),
            "{master:?}"
        );
        assert_eq!(alpha_cutoff_bounds(&module), [0.0, 0.25], "{master:?}");

        let body = &fragment_entry(&module).function.body;
        assert_eq!(discards(body), 1, "{master:?}");
        assert!(
            !body.iter().any(|statement| matches!(statement, Statement::Kill)),
            "{master:?} discards every fragment"
        );
    }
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

fn fragment_entry(module: &Module) -> &EntryPoint {
    module
        .entry_points
        .iter()
        .find(|entry| entry.name == "fs_main")
        .expect("the module has the fragment entry point")
}

/// The result `fs_main` returns.
fn fragment_result(module: &Module) -> &naga::FunctionResult {
    fragment_entry(module)
        .function
        .result
        .as_ref()
        .expect("fs_main returns a value")
}

/// Whether `function` picks between a value and its negation by the face the
/// fragment belongs to, the negation on a back face.
fn flips_the_normal_of_a_back_face(function: &Function) -> bool {
    function.expressions.iter().any(|(_, expression)| {
        let Expression::Select {
            condition,
            accept,
            reject,
        } = expression
        else {
            return false;
        };
        let Expression::FunctionArgument(argument) = function.expressions[*condition] else {
            return false;
        };
        function.arguments[argument as usize].binding == Some(Binding::BuiltIn(BuiltIn::FrontFacing))
            && matches!(
                function.expressions[*reject],
                Expression::Unary { op: UnaryOperator::Negate, expr } if expr == *accept
            )
    })
}

/// The constants `fs_main` compares the material's alpha cutoff to, each of
/// which the cutoff must exceed.
fn alpha_cutoff_bounds(module: &Module) -> Vec<f32> {
    let function = &fragment_entry(module).function;
    function
        .expressions
        .iter()
        .filter_map(|(_, expression)| match *expression {
            Expression::Binary {
                op: BinaryOperator::Greater,
                left,
                right,
            } if reads_alpha_cutoff(module, function, left) => Some(right),
            Expression::Binary {
                op: BinaryOperator::Less,
                left,
                right,
            } if reads_alpha_cutoff(module, function, right) => Some(left),
            _ => None,
        })
        .flat_map(|bound| evaluate(module, function, bound))
        .collect()
}

fn reads_alpha_cutoff(module: &Module, function: &Function, expression: Handle<Expression>) -> bool {
    let Expression::Load { pointer } = function.expressions[expression] else {
        return false;
    };
    let Expression::AccessIndex { base, index } = function.expressions[pointer] else {
        return false;
    };
    let Expression::GlobalVariable(variable) = function.expressions[base] else {
        return false;
    };
    let TypeInner::Struct { members, .. } = &module.types[module.global_variables[variable].ty].inner else {
        return false;
    };
    members[index as usize].name.as_deref() == Some("alpha_cutoff")
}

/// How many `discard` statements `block` holds, nested ones included.
fn discards(block: &Block) -> usize {
    block
        .iter()
        .map(|statement| match statement {
            Statement::Kill => 1,
            Statement::Block(block) => discards(block),
            Statement::If { accept, reject, .. } => discards(accept) + discards(reject),
            _ => 0,
        })
        .sum()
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
    let function = &fragment_entry(module).function;
    evaluate(module, function, returned_value(function))
}

/// The expression `function` returns.
fn returned_value(function: &Function) -> Handle<Expression> {
    function
        .body
        .iter()
        .find_map(|statement| match statement {
            Statement::Return { value } => *value,
            _ => None,
        })
        .expect("the function returns a value")
}

fn evaluate(module: &Module, function: &Function, expression: Handle<Expression>) -> Vec<f32> {
    match &function.expressions[expression] {
        Expression::Literal(Literal::F32(value)) => vec![*value],
        Expression::Compose { components, .. } => components
            .iter()
            .flat_map(|component| evaluate(module, function, *component))
            .collect(),
        Expression::Swizzle { size, vector, pattern } => {
            let source = evaluate(module, function, *vector);
            pattern[..*size as usize]
                .iter()
                .map(|component| source[*component as usize])
                .collect()
        }
        Expression::AccessIndex { base, index } => vec![evaluate(module, function, *base)[*index as usize]],
        Expression::CallResult(callee) => {
            let arguments = function
                .body
                .iter()
                .find_map(|statement| match statement {
                    Statement::Call {
                        arguments,
                        result: Some(result),
                        ..
                    } if *result == expression => Some(arguments),
                    _ => None,
                })
                .expect("the call that yields the value is in the body");
            let callee = &module.functions[*callee];
            let returned = &callee.expressions[returned_value(callee)];
            let Expression::FunctionArgument(index) = returned else {
                panic!("the called function returns {returned:?}, not one of its arguments");
            };
            evaluate(module, function, arguments[*index as usize])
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
        texture_color_space: Default::default(),
    }];
    assert_eq!(
        material_member(&emitted_module(&with_count), "Count"),
        &TypeInner::Scalar(naga::Scalar::I32)
    );
}

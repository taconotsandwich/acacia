use naga::{
    Block, Expression, Function, Handle, Literal, MathFunction, Module, ResourceBinding, Statement, TypeInner,
    VectorSize,
};

use super::*;

/// Where a generated provider binds its material uniform block.
const MATERIAL_UNIFORMS: ResourceBinding = ResourceBinding { group: 3, binding: 0 };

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
fn emits_naga_valid_unlit_and_pbr_surface_providers() {
    let unlit = graph(
        MasterType::Unlit,
        vec![
            node(1, NodeKind::ConstVec4([0.2, 0.4, 0.6, 1.0])),
            node(100, NodeKind::Master),
        ],
        vec![edge(1, 100, 0)],
    );
    let unlit = composed_module(&unlit);
    assert_eq!(
        returned_type(&unlit, function(&unlit, "sample_unlit_surface")).inner,
        TypeInner::Vector {
            size: VectorSize::Quad,
            scalar: naga::Scalar::F32
        }
    );
    assert_eq!(unlit_surface_output(&unlit), [0.2, 0.4, 0.6, 1.0]);

    let pbr = graph(
        MasterType::Pbr,
        vec![
            node(1, NodeKind::ConstVec3([0.2, 0.4, 0.6])),
            node(2, NodeKind::ConstFloat(0.01)),
            node(100, NodeKind::Master),
        ],
        vec![edge(1, 100, 0), edge(2, 100, 3)],
    );
    let pbr = composed_module(&pbr);
    let surface = function(&pbr, "sample_pbr_surface");
    assert_eq!(returned_type(&pbr, surface).name.as_deref(), Some("PbrSurface"));
    let base = surface
        .body
        .iter()
        .find_map(|statement| match statement {
            Statement::Call {
                function, arguments, ..
            } if pbr.functions[*function].name.as_deref() == Some("pbr_surface_base") => Some(arguments),
            _ => None,
        })
        .expect("the PBR surface starts from the engine's base surface");
    assert_eq!(evaluate(surface, base[0]), [0.2, 0.4, 0.6, 1.0], "base color");
    assert_eq!(evaluate(surface, base[3]), [0.04], "roughness keeps its floor");
    assert_eq!(
        copied_members(&pbr, surface),
        [("gi_index", "gi_index"), ("lightmap_uv", "lightmap_uv")]
    );
    for hook in [
        "material_double_sided",
        "material_alpha_cutoff",
        "material_has_clearcoat",
        "material_has_sheen",
        "material_has_anisotropy",
        "material_ior",
        "material_attenuation_color",
        "material_attenuation_distance",
    ] {
        function(&pbr, hook);
    }
}

#[test]
fn a_provider_imports_nothing_and_has_no_entry_point() {
    for master in [MasterType::Unlit, MasterType::Pbr] {
        let graph = graph(master, vec![node(100, NodeKind::Master)], vec![]);
        let (provider, _, _) = lowered(&graph);
        preprocess(
            GENERATED_ROOT_PATH,
            &provider,
            &BTreeSet::new(),
            &InMemorySourceProvider::new(),
        )
        .unwrap_or_else(|error| panic!("{master:?} imports a source: {error}"));
        for entry in composed_module(&graph).entry_points {
            assert!(
                !provider.contains(&format!("fn {}(", entry.name)),
                "{master:?} defines the entry point {}",
                entry.name
            );
        }
    }
}

#[test]
fn surface_state_reads_the_engine_members_for_every_master() {
    for (master, alpha_port, surface) in [
        (MasterType::Unlit, 1, "sample_unlit_surface"),
        (MasterType::Pbr, 6, "sample_pbr_surface"),
    ] {
        let graph = graph(
            master,
            vec![node(1, NodeKind::ConstFloat(0.25)), node(100, NodeKind::Master)],
            vec![edge(1, 100, alpha_port)],
        );
        let module = composed_module(&graph);
        assert_eq!(
            material_member(&module, "_acacia_alpha_cutoff"),
            &TypeInner::Scalar(naga::Scalar::F32),
            "{master:?}"
        );
        assert_eq!(
            material_member(&module, "_acacia_double_sided"),
            &TypeInner::Scalar(naga::Scalar::U32),
            "{master:?}"
        );
        let cutoff = function(&module, "material_alpha_cutoff");
        assert_eq!(
            loaded_material_member(&module, cutoff, returned_value(cutoff)),
            Some("_acacia_alpha_cutoff"),
            "{master:?}"
        );
        // The passes cut against the hook; the provider only answers it.
        assert_eq!(discards(&function(&module, surface).body), 0, "{master:?}");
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

/// The function `name` of `module`.
fn function<'m>(module: &'m Module, name: &str) -> &'m Function {
    module
        .functions
        .iter()
        .map(|(_, function)| function)
        .find(|function| function.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("the module has no {name}"))
}

/// The type `function` returns.
fn returned_type<'m>(module: &'m Module, function: &Function) -> &'m naga::Type {
    let result = function.result.as_ref().expect("the function returns a value");
    &module.types[result.ty]
}

/// The members of its input that `function` copies into a local struct, each
/// with the member it writes.
fn copied_members<'m>(module: &'m Module, function: &Function) -> Vec<(&'m str, &'m str)> {
    function
        .body
        .iter()
        .filter_map(|statement| {
            let Statement::Store { pointer, value } = statement else {
                return None;
            };
            let Expression::AccessIndex { base, index } = function.expressions[*pointer] else {
                return None;
            };
            let Expression::LocalVariable(local) = function.expressions[base] else {
                return None;
            };
            let written = member_name(module, function.local_variables[local].ty, index);
            let Expression::AccessIndex { base, index } = function.expressions[*value] else {
                return None;
            };
            let Expression::FunctionArgument(argument) = function.expressions[base] else {
                return None;
            };
            let read = member_name(module, function.arguments[argument as usize].ty, index);
            Some((written, read))
        })
        .collect()
}

fn member_name(module: &Module, ty: Handle<naga::Type>, index: u32) -> &str {
    let TypeInner::Struct { members, .. } = &module.types[ty].inner else {
        panic!("{:?} is not a struct", module.types[ty]);
    };
    members[index as usize].name.as_deref().expect("the member has a name")
}

/// The member of the material uniform block `expression` loads, if it loads
/// one.
fn loaded_material_member<'m>(
    module: &'m Module,
    function: &Function,
    expression: Handle<Expression>,
) -> Option<&'m str> {
    let Expression::Load { pointer } = function.expressions[expression] else {
        return None;
    };
    let Expression::AccessIndex { base, index } = function.expressions[pointer] else {
        return None;
    };
    let Expression::GlobalVariable(variable) = function.expressions[base] else {
        return None;
    };
    let variable = &module.global_variables[variable];
    (variable.binding == Some(MATERIAL_UNIFORMS)).then(|| member_name(module, variable.ty, index))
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

/// Compiles `graph` and returns the module its provider composes into behind
/// the engine sources its surface contract imports.
fn composed_module(graph: &GraphIR) -> Module {
    let compiled = compile_graph(graph, &BTreeSet::new()).expect("the graph compiles");
    let composed = compiled.compose(&BTreeSet::new()).expect("the provider composes");
    naga::front::wgsl::parse_str(&composed).expect("the composed module parses")
}

/// Evaluates the colour `sample_unlit_surface` returns from the function's
/// own expressions. The graphs that use it feed the master from constants
/// only.
fn unlit_surface_output(module: &Module) -> Vec<f32> {
    let surface = function(module, "sample_unlit_surface");
    evaluate(surface, returned_value(surface))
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
        Expression::AccessIndex { base, index } => vec![evaluate(function, *base)[*index as usize]],
        Expression::Math {
            fun: MathFunction::Max,
            arg,
            arg1: Some(floor),
            ..
        } => vec![evaluate(function, *arg)[0].max(evaluate(function, *floor)[0])],
        other => panic!("the surface's value depends on {other:?}, not only on constants"),
    }
}

/// The type of one member of the material uniform block at group 3, binding 0.
fn material_member<'m>(module: &'m Module, name: &str) -> &'m TypeInner {
    let block = module
        .global_variables
        .iter()
        .find(|(_, variable)| variable.binding == Some(MATERIAL_UNIFORMS))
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
    assert_eq!(unlit_surface_output(&composed_module(&swizzled)), [0.2, 0.4, 0.6, 1.0]);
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
        material_member(&composed_module(&with_count), "Count"),
        &TypeInner::Scalar(naga::Scalar::I32)
    );
}

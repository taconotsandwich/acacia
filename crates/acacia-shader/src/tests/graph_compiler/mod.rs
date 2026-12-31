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
        let (provider, ..) = lowered(&graph);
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
fn integer_and_bool_constants_emit_typed_naga_valid_values() {
    for (kind, value) in [
        (NodeKind::ConstInt(i32::MIN), "i32(-2147483648)"),
        (NodeKind::ConstUInt(u32::MAX), "4294967295u"),
        (NodeKind::ConstBool(true), "1u"),
        (NodeKind::ConstBool(false), "0u"),
    ] {
        let graph = graph(
            MasterType::Unlit,
            vec![node(1, kind.clone()), node(100, NodeKind::Master)],
            vec![edge(1, 100, 1)],
        );
        let compiled = compile_graph(&graph, &BTreeSet::new()).expect("constant graph");
        assert!(compiled.wgsl.contains(&format!("let n1 = {value};")), "{kind:?}");
        assert!(compiled.wgsl.contains("f32(n1)"), "{kind:?}");
        let composed = compiled.compose(&BTreeSet::new()).expect("provider composes");
        let module = naga::front::wgsl::parse_str(&composed).expect("composed module parses");
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|error| panic!("{kind:?}: {error:?}"));
    }
}

/// A Branch reading `predicate` between `on_true` and `on_false`, into the
/// unlit colour.
fn branch_graph(predicate: NodeKind, on_true: NodeKind, on_false: NodeKind) -> GraphIR {
    graph(
        MasterType::Unlit,
        vec![
            node(1, predicate),
            node(2, on_true),
            node(3, on_false),
            node(4, NodeKind::Branch),
            node(100, NodeKind::Master),
        ],
        vec![edge(1, 4, 0), edge(2, 4, 1), edge(3, 4, 2), edge(4, 100, 0)],
    )
}

#[test]
fn branch_selects_on_a_bool_between_its_unified_inputs() {
    let compiled = compile_graph(
        &branch_graph(
            NodeKind::ConstBool(true),
            NodeKind::ConstFloat(0.25),
            NodeKind::ConstVec3([0.0, 0.5, 1.0]),
        ),
        &BTreeSet::new(),
    )
    .expect("branch graph");
    assert!(
        compiled.wgsl.contains("let n4 = select(n3, vec3<f32>(n2), n1 != 0u);"),
        "{}",
        compiled.wgsl
    );
    let composed = compiled.compose(&BTreeSet::new()).expect("provider composes");
    let module = naga::front::wgsl::parse_str(&composed).expect("composed module parses");
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("branch provider validates");
}

#[test]
fn branch_refuses_a_predicate_that_is_not_a_bool_and_inputs_that_do_not_unify() {
    for predicate in [NodeKind::ConstFloat(1.0), NodeKind::ConstInt(1), NodeKind::ConstUInt(1)] {
        let error = compile_graph(
            &branch_graph(predicate.clone(), NodeKind::ConstFloat(1.0), NodeKind::ConstFloat(0.0)),
            &BTreeSet::new(),
        )
        .expect_err("only a Bool selects");
        assert!(
            matches!(error, CompileError::IncompatibleTypes { to: PortType::Bool, .. }),
            "{predicate:?}: {error:?}"
        );
    }
    let error = compile_graph(
        &branch_graph(
            NodeKind::ConstBool(false),
            NodeKind::ConstVec3([0.0; 3]),
            NodeKind::ConstVec2([0.0; 2]),
        ),
        &BTreeSet::new(),
    );
    assert!(
        matches!(
            error,
            Err(CompileError::IncompatibleTypes {
                from: PortType::Vec2,
                to: PortType::Vec3,
            })
        ),
        "{error:?}"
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

    let (a_wgsl, a_lobes, a_layout, a_warnings) = lowered(&ordered);
    let (b_wgsl, b_lobes, b_layout, b_warnings) = lowered(&shuffled);

    assert_eq!(a_wgsl, b_wgsl);
    assert_eq!(a_lobes, b_lobes);
    assert_eq!(a_layout, b_layout);
    assert_eq!(a_warnings, b_warnings);
}

/// Lowers `graph` through the sort and the emitter.
fn lowered(graph: &GraphIR) -> (String, ShaderGraphPbrLobes, layout::GraphMaterialLayout, Vec<String>) {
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
        texture_wrap_mode: Default::default(),
    }];
    assert_eq!(
        material_member(&composed_module(&with_count), "Count"),
        &TypeInner::Scalar(naga::Scalar::I32)
    );
}

/// An unlit graph whose colour samples the texture property `Probe`, of type
/// `texture`, through `sample` at the `coordinates` on its later inputs.
fn sampling_graph(texture: PortType, sample: NodeKind, coordinates: &[NodeKind]) -> GraphIR {
    let mut nodes = vec![
        node(1, NodeKind::Property("Probe".into())),
        node(10, sample),
        node(100, NodeKind::Master),
    ];
    let mut edges = vec![edge(1, 10, 0), edge(10, 100, 0)];
    for (port, coordinate) in (1..).zip(coordinates) {
        nodes.push(node(port + 1, coordinate.clone()));
        edges.push(edge(port + 1, 10, port));
    }
    let mut sampling = graph(MasterType::Unlit, nodes, edges);
    sampling.properties = vec![PropertyIR {
        name: "Probe".into(),
        port_type: texture,
        default_value: None,
        texture_color_space: Default::default(),
        texture_wrap_mode: Default::default(),
    }];
    sampling
}

#[test]
fn cube_and_array_textures_sample_through_their_own_bindings_and_refuse_a_2d_texture() {
    let cases = [
        (
            PortType::TextureCube,
            NodeKind::SampleCube,
            vec![NodeKind::ConstVec3([0.0, 1.0, 0.0])],
            "_sampler, n2);",
        ),
        (
            PortType::Texture2DArray,
            NodeKind::SampleArray,
            vec![NodeKind::ConstVec2([0.5, 0.5]), NodeKind::ConstFloat(2.0)],
            "_sampler, n2, i32(n3));",
        ),
    ];
    for (texture, sample, coordinates, call_tail) in cases {
        let sampling = sampling_graph(texture, sample.clone(), &coordinates);
        let compiled = compile_graph(&sampling, &BTreeSet::new()).expect("sampling graph");
        let name = &compiled
            .layout
            .texture("Probe")
            .expect("the texture is bound")
            .wgsl_name;
        let call = format!("let n10 = textureSample({name}_texture, {name}{call_tail}");
        assert!(compiled.wgsl.contains(&call), "{sample:?}: {}", compiled.wgsl);
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&composed_module(&sampling))
            .unwrap_or_else(|error| panic!("{sample:?}: {error:?}"));

        let error = compile_graph(
            &sampling_graph(PortType::Texture2D, sample.clone(), &coordinates),
            &BTreeSet::new(),
        );
        assert!(
            matches!(
                error,
                Err(CompileError::IncompatibleTypes { from: PortType::Texture2D, to }) if to == texture
            ),
            "{sample:?}: {error:?}"
        );
    }
}

/// A PBR graph whose master takes each `(constant, input)` feed, the constant
/// at node `n` for the feed's 1-based position.
fn pbr_graph(feeds: &[(NodeKind, u32)]) -> GraphIR {
    let mut nodes = vec![node(100, NodeKind::Master)];
    let mut edges = Vec::new();
    for (id, (kind, port)) in (1..).zip(feeds) {
        nodes.push(node(id, kind.clone()));
        edges.push(edge(id, 100, *port));
    }
    graph(MasterType::Pbr, nodes, edges)
}

/// Asserts `compiled` carries exactly `lobes`: in its reflection, in the slab
/// hooks the passes route by, and in the tangent helper only anisotropy calls.
fn assert_lobes(compiled: &CompiledGraph, lobes: ShaderGraphPbrLobes) {
    assert_eq!(compiled.lobes, lobes);
    assert_eq!(compiled.reflection().master, ShaderGraphMaster::Pbr { lobes });
    for (hook, on) in [
        ("material_has_clearcoat", lobes.clearcoat),
        ("material_has_sheen", lobes.sheen),
        ("material_has_anisotropy", lobes.anisotropy),
    ] {
        let answer = format!("fn {hook}() -> bool {{ return {on}; }}");
        assert!(compiled.wgsl.contains(&answer), "{answer}");
    }
    assert_eq!(compiled.wgsl.contains("fn sg_anisotropy_tangent("), lobes.anisotropy);
}

#[test]
fn a_pbr_master_without_lobe_feeds_keeps_every_lobe_at_rest() {
    let graph = pbr_graph(&[(NodeKind::ConstVec3([0.2, 0.4, 0.6]), 0)]);
    let compiled = compile_graph(&graph, &BTreeSet::new()).expect("PBR graph");

    assert_lobes(&compiled, ShaderGraphPbrLobes::default());
    for field in ["clearcoat", "sheen", "specular", "transmission", "thickness", "aniso"] {
        assert!(!compiled.wgsl.contains(&format!("surface.{field}")), "{field}");
    }
}

#[test]
fn each_fed_lobe_input_turns_on_its_lobe_with_the_built_in_defaults() {
    let lobe = |set: fn(&mut ShaderGraphPbrLobes)| {
        let mut lobes = ShaderGraphPbrLobes::default();
        set(&mut lobes);
        lobes
    };
    let clearcoat = lobe(|lobes| lobes.clearcoat = true);
    let sheen = lobe(|lobes| lobes.sheen = true);
    let specular = lobe(|lobes| lobes.specular = true);
    let anisotropy = lobe(|lobes| lobes.anisotropy = true);
    let transmission = lobe(|lobes| lobes.transmission = true);
    let float = NodeKind::ConstFloat(0.5);
    let vec3 = NodeKind::ConstVec3([0.0, 1.0, 0.0]);
    let cases: [(u32, &NodeKind, ShaderGraphPbrLobes, [&str; 3]); 12] = [
        (
            7,
            &float,
            clearcoat,
            [
                "surface.clearcoat = saturate(n1);",
                "surface.clearcoat_roughness = 0.0;",
                "surface.clearcoat_normal = normalize(in.world_normal);",
            ],
        ),
        (
            8,
            &float,
            clearcoat,
            [
                "surface.clearcoat = saturate(0.0);",
                "surface.clearcoat_roughness = n1;",
                "surface.clearcoat_normal = normalize(in.world_normal);",
            ],
        ),
        (
            9,
            &vec3,
            clearcoat,
            [
                "surface.clearcoat = saturate(0.0);",
                "surface.clearcoat_roughness = 0.0;",
                "surface.clearcoat_normal = normalize(n1);",
            ],
        ),
        (
            10,
            &vec3,
            sheen,
            [
                "surface.sheen_color = max(n1, vec3<f32>(0.0));",
                "surface.sheen_roughness = saturate(0.0);",
                "",
            ],
        ),
        (
            11,
            &float,
            sheen,
            [
                "surface.sheen_color = max(vec3<f32>(0.0), vec3<f32>(0.0));",
                "surface.sheen_roughness = saturate(n1);",
                "",
            ],
        ),
        (
            12,
            &float,
            specular,
            [
                "let _out_specular = n1;",
                "surface.specular_f0 = min(vec3<f32>(0.04) * vec3<f32>(1.0), vec3<f32>(1.0)) * _out_specular;",
                "surface.specular_f90 = _out_specular;",
            ],
        ),
        (
            13,
            &vec3,
            specular,
            [
                "let _out_specular = 1.0;",
                "surface.specular_f0 = min(vec3<f32>(0.04) * n1, vec3<f32>(1.0)) * _out_specular;",
                "surface.specular_f90 = _out_specular;",
            ],
        ),
        (
            14,
            &float,
            anisotropy,
            [
                "surface.aniso_t = sg_anisotropy_tangent(in, surface.normal, vec2<f32>(1.0, 0.0), 0.0);",
                "surface.anisotropy = select(0.0, clamp(n1, -1.0, 1.0), dot(surface.aniso_t, surface.aniso_t) > 0.0);",
                "",
            ],
        ),
        (
            15,
            &float,
            anisotropy,
            [
                "surface.aniso_t = sg_anisotropy_tangent(in, surface.normal, vec2<f32>(1.0, 0.0), n1);",
                "surface.anisotropy = select(0.0, clamp(0.0, -1.0, 1.0), dot(surface.aniso_t, surface.aniso_t) > 0.0);",
                "",
            ],
        ),
        (
            16,
            &NodeKind::ConstVec2([0.0, 1.0]),
            anisotropy,
            [
                "surface.aniso_t = sg_anisotropy_tangent(in, surface.normal, n1, 0.0);",
                "surface.anisotropy = select(0.0, clamp(0.0, -1.0, 1.0), dot(surface.aniso_t, surface.aniso_t) > 0.0);",
                "",
            ],
        ),
        (
            17,
            &float,
            transmission,
            [
                "surface.transmission = saturate(n1);",
                "surface.thickness = max(0.0, 0.0);",
                "",
            ],
        ),
        (
            18,
            &float,
            transmission,
            [
                "surface.transmission = saturate(0.0);",
                "surface.thickness = max(n1, 0.0);",
                "",
            ],
        ),
    ];

    for (port, kind, lobes, statements) in cases {
        let graph = pbr_graph(&[((*kind).clone(), port)]);
        let compiled = compile_graph(&graph, &BTreeSet::new()).expect("lobe graph");

        assert_lobes(&compiled, lobes);
        let body: Vec<&str> = compiled
            .wgsl
            .lines()
            .map(str::trim)
            .skip_while(|line| !line.starts_with(");"))
            .skip(1)
            .take_while(|line| !line.starts_with("surface.gi_index"))
            .collect();
        let expected: Vec<&str> = statements.into_iter().filter(|line| !line.is_empty()).collect();
        assert_eq!(body, expected, "input {port}");
    }
}

#[test]
fn a_master_fed_on_every_lobe_input_carries_every_lobe() {
    let feeds: Vec<(NodeKind, u32)> = (7..=18)
        .map(|port| {
            let kind = match port {
                9 | 10 | 13 => NodeKind::ConstVec3([0.25, 0.5, 0.75]),
                16 => NodeKind::ConstVec2([0.0, 1.0]),
                _ => NodeKind::ConstFloat(0.5),
            };
            (kind, port)
        })
        .collect();
    let compiled = compile_graph(&pbr_graph(&feeds), &BTreeSet::new()).expect("lobed graph");

    assert_lobes(
        &compiled,
        ShaderGraphPbrLobes {
            clearcoat: true,
            sheen: true,
            specular: true,
            anisotropy: true,
            transmission: true,
        },
    );
}

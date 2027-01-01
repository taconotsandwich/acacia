use super::*;
use acacia_core::{VariableScope, Vector4};
use acacia_graph::{EdgeId, GraphDocument, GraphEdge, GraphEndpoint, descriptor};
use acacia_graph::{GraphAssetValue, GraphNode, GraphVariable, VariableId};
use acacia_image::{ImageFormat, ImageMip, Texture, engine::texture_new};
use acacia_loader::Handle;
use acacia_shader::shader_graph_node_kinds;
use acacia_shader_test_support::{graph_authoring::bake_graph_with_textures, loaded};

const MIPS: [[u8; 4]; 3] = [[128, 0, 0, 255], [0, 128, 0, 255], [0, 0, 128, 255]];

#[derive(Clone, Copy, Debug)]
enum Sampling {
    Lod(f64),
    Gradient([f64; 2], [f64; 2]),
    Bias(f64),
}

fn node(kind: &str) -> GraphNode {
    shader_graph_node_kinds()
        .into_iter()
        .find(|entry| entry.reference.key.as_str() == kind)
        .unwrap()
        .instantiate([0.0, 0.0], None)
        .unwrap()
}

fn connect(graph: &mut GraphDocument, from: &GraphNode, port: usize, to: &GraphNode, input: usize) {
    graph.edges.push(GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_VALUE).unwrap(),
        from: GraphEndpoint {
            node: from.id,
            port: Some(from.ports[port].id),
        },
        to: GraphEndpoint {
            node: to.id,
            port: Some(to.ports[input].id),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    });
}

fn texture() -> Handle<Texture> {
    let mips = vec![
        ImageMip {
            width: 32,
            height: 32,
            data: MIPS[1].repeat(32 * 32),
        },
        ImageMip {
            width: 16,
            height: 16,
            data: MIPS[2].repeat(16 * 16),
        },
    ];
    loaded(texture_new(64, 64, ImageFormat::Rgba8, MIPS[0].repeat(64 * 64), mips))
}

fn graph(mode: Sampling, linear: bool, texture: &Handle<Texture>) -> GraphDocument {
    let mut graph = graph_of(Keys::NODE_OUTPUT_UNLIT, &[]);
    let output = graph.nodes[0].clone();
    let variable = VariableId::new();
    graph.variables.push(GraphVariable {
        id: variable,
        name: "Map".into(),
        data_type: descriptor(Keys::TYPE_TEXTURE_2D).unwrap(),
        scope: VariableScope::Input,
        default_value: Some(GraphValue::Asset(GraphAssetValue {
            asset: texture.id(),
            expected: None,
        })),
        order: 0,
        extensions: if linear {
            [(Keys::TEXTURE_COLOR_SPACE.into(), "linear".into())].into()
        } else {
            Default::default()
        },
    });
    let mut parameter = node(Keys::NODE_CONSTANT_COLOR);
    parameter.kind = descriptor(Keys::NODE_PARAMETER).unwrap();
    parameter.properties.clear();
    parameter.properties.insert(
        descriptor(Keys::PROPERTY_VARIABLE).unwrap().key,
        GraphValue::Variable(variable),
    );
    parameter.ports[0].definition = descriptor(Keys::PORT_OUTPUT).unwrap();
    parameter.ports[0].data_type = descriptor(Keys::TYPE_TEXTURE_2D).unwrap();
    let key = match mode {
        Sampling::Lod(_) => Keys::NODE_SAMPLE_TEXTURE_2D_LOD,
        Sampling::Gradient(..) => Keys::NODE_SAMPLE_TEXTURE_2D_GRADIENT,
        Sampling::Bias(_) => Keys::NODE_SAMPLE_TEXTURE_2D_BIAS,
    };
    let mut sample = node(key);
    match mode {
        Sampling::Lod(value) | Sampling::Bias(value) => sample.ports[2].default_value = Some(GraphValue::F64(value)),
        Sampling::Gradient(x, y) => {
            sample.ports[2].default_value = Some(GraphValue::Vec2(x));
            sample.ports[3].default_value = Some(GraphValue::Vec2(y));
        }
    }
    if matches!(mode, Sampling::Bias(_)) {
        // A 64-pixel viewport over a 64-texel texture gives implicit LOD 0;
        // bias therefore selects the same mip as an explicit LOD of its value.
        let uv = node(Keys::NODE_SCREEN_POSITION);
        connect(&mut graph, &uv, 0, &sample, 1);
        graph.nodes.push(uv);
    }
    connect(&mut graph, &parameter, 0, &sample, 0);
    connect(&mut graph, &sample, sample.ports.len() - 1, &output, 0);
    graph.nodes.extend([parameter, sample]);
    graph
}

fn color_at(lod: f32, linear: bool) -> [f32; 4] {
    let decode = |value: u8| {
        let value = f32::from(value) / 255.0;
        if linear {
            value
        } else if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let low = lod.floor() as usize;
    let high = lod.ceil() as usize;
    std::array::from_fn(|channel| {
        decode(MIPS[low][channel]) * (1.0 - lod.fract()) + decode(MIPS[high][channel]) * lod.fract()
    })
}

#[test]
fn explicit_sampling_selects_mips_and_preserves_texture_colour_space() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let texture = texture();
    let modes = [
        (Sampling::Lod(0.0), 0.0),
        (Sampling::Lod(1.0), 1.0),
        (Sampling::Lod(2.0), 2.0),
        (Sampling::Lod(0.5), 0.5),
        (Sampling::Gradient([0.0; 2], [0.0; 2]), 0.0),
        (Sampling::Gradient([2.0 / 64.0, 0.0], [0.0, 1.0 / 64.0]), 1.0),
        (Sampling::Gradient([1.0 / 64.0, 0.0], [0.0, 4.0 / 64.0]), 2.0),
        (Sampling::Bias(0.0), 0.0),
        (Sampling::Bias(1.0), 1.0),
        (Sampling::Bias(2.0), 2.0),
        (Sampling::Bias(-1.0), 0.0),
    ];
    for linear in [false, true] {
        let mut colours = Vec::new();
        for (mode, lod) in modes {
            let [r, g, b, a] = color_at(lod, linear);
            let expected = UnlitMaterial::default().with_base_color(Color::from_linear(Vector4::new(r, g, b, a)));
            let want = world_space_pixels(&gpu, 1, &expected, None, &[], NO_EXTRA);
            let graph =
                bake_graph_with_textures(&graph(mode, linear, &texture), AlphaMode::Opaque, vec![texture.clone()]);
            assert_eq!(
                graph_pixels(&gpu, 1, &graph, &[], NO_EXTRA),
                want,
                "{mode:?}, linear={linear}"
            );
            colours.push(want[1]);
        }
        assert_ne!(colours[0], colours[1], "the mip colours must be distinguishable");
        assert_ne!(colours[1], colours[2]);
        assert_ne!(colours[0], colours[3], "fractional LOD must blend mips");
        assert_ne!(colours[1], colours[3]);
    }
}

fn striped_texture() -> Handle<Texture> {
    let columns: [[u8; 4]; 4] = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 0, 255]];
    let mut data = Vec::with_capacity(4 * 4 * 4);
    for _ in 0..4 {
        for column in columns {
            data.extend_from_slice(&column);
        }
    }
    loaded(texture_new(4, 4, ImageFormat::Rgba8, data, Vec::new()))
}

fn wrap_graph(wrap: Option<&str>, texture: &Handle<Texture>) -> GraphDocument {
    let mut graph = graph_of(Keys::NODE_OUTPUT_UNLIT, &[]);
    let output = graph.nodes[0].clone();
    let variable = VariableId::new();
    let mut extensions = acacia_graph::OpaqueTable::new();
    extensions.insert(Keys::TEXTURE_COLOR_SPACE.into(), "linear".into());
    if let Some(wrap) = wrap {
        extensions.insert(Keys::TEXTURE_WRAP.into(), wrap.into());
    }
    graph.variables.push(GraphVariable {
        id: variable,
        name: "Stripes".into(),
        data_type: descriptor(Keys::TYPE_TEXTURE_2D).unwrap(),
        scope: VariableScope::Input,
        default_value: Some(GraphValue::Asset(GraphAssetValue {
            asset: texture.id(),
            expected: None,
        })),
        order: 0,
        extensions,
    });
    let mut parameter = node(Keys::NODE_CONSTANT_COLOR);
    parameter.kind = descriptor(Keys::NODE_PARAMETER).unwrap();
    parameter.properties.clear();
    parameter.properties.insert(
        descriptor(Keys::PROPERTY_VARIABLE).unwrap().key,
        GraphValue::Variable(variable),
    );
    parameter.ports[0].definition = descriptor(Keys::PORT_OUTPUT).unwrap();
    parameter.ports[0].data_type = descriptor(Keys::TYPE_TEXTURE_2D).unwrap();
    let mut sample = node(Keys::NODE_SAMPLE_TEXTURE_2D);
    // For a 4-column texture (texel centres at 0.125, 0.375, 0.625, 0.875),
    // u = 1.375 hits column 1 (green) under Repeat, column 2 (blue) under
    // Mirror, and column 3 (yellow) under Clamp.
    sample.ports[1].default_value = Some(GraphValue::Vec2([1.375, 0.5]));
    connect(&mut graph, &parameter, 0, &sample, 0);
    connect(&mut graph, &sample, 2, &output, 0);
    graph.nodes.extend([parameter, sample]);
    graph
}

#[test]
fn texture_wrap_defaults_to_repeat_and_respects_clamp_and_mirror_extensions() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let texture = striped_texture();
    let cases = [
        (None, [0.0, 1.0, 0.0, 1.0]),
        (Some("repeat"), [0.0, 1.0, 0.0, 1.0]),
        (Some("mirror"), [0.0, 0.0, 1.0, 1.0]),
        (Some("clamp"), [1.0, 1.0, 0.0, 1.0]),
    ];
    let mut distinct = Vec::new();
    for (wrap, [r, g, b, a]) in cases {
        let expected = UnlitMaterial::default().with_base_color(Color::from_linear(Vector4::new(r, g, b, a)));
        let want = world_space_pixels(&gpu, 1, &expected, None, &[], NO_EXTRA);
        let baked = bake_graph_with_textures(&wrap_graph(wrap, &texture), AlphaMode::Opaque, vec![texture.clone()]);
        assert_eq!(graph_pixels(&gpu, 1, &baked, &[], NO_EXTRA), want, "wrap={wrap:?}");
        distinct.push(want[1]);
    }
    assert_eq!(distinct[0], distinct[1], "unset wrap must match explicit repeat");
    assert_ne!(distinct[1], distinct[2], "repeat and mirror must differ");
    assert_ne!(distinct[1], distinct[3], "repeat and clamp must differ");
    assert_ne!(distinct[2], distinct[3], "mirror and clamp must differ");
}

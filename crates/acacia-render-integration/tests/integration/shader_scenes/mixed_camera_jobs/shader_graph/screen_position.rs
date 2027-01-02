use super::*;
use acacia_core::Vector4;
use acacia_graph::{EdgeId, GraphDocument, GraphEdge, GraphEndpoint, GraphNode, descriptor};
use acacia_render::CameraViewport;
use acacia_render3d::Camera3D;
use acacia_shader::shader_graph_node_kinds;
use acacia_shader_test_support::SIZE;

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

fn screen_graph() -> GraphDocument {
    let mut graph = graph_of(Keys::NODE_OUTPUT_UNLIT, &[]);
    let output = graph.nodes[0].clone();
    let screen = node(Keys::NODE_SCREEN_POSITION);
    let mut x_axis = node(Keys::NODE_CONSTANT_VEC2);
    x_axis.properties.insert(
        descriptor(Keys::PROPERTY_VALUE).unwrap().key,
        GraphValue::Vec2([1.0, 0.0]),
    );
    let mut y_axis = node(Keys::NODE_CONSTANT_VEC2);
    y_axis.properties.insert(
        descriptor(Keys::PROPERTY_VALUE).unwrap().key,
        GraphValue::Vec2([0.0, 1.0]),
    );
    let x = node(Keys::NODE_DOT);
    let y = node(Keys::NODE_DOT);
    let color = node(Keys::NODE_COMBINE);
    connect(&mut graph, &screen, 0, &x, 0);
    connect(&mut graph, &x_axis, 0, &x, 1);
    connect(&mut graph, &screen, 0, &y, 0);
    connect(&mut graph, &y_axis, 0, &y, 1);
    connect(&mut graph, &x, 2, &color, 0);
    connect(&mut graph, &y, 2, &color, 1);
    connect(&mut graph, &color, 4, &output, 0);
    graph.nodes.extend([screen, x_axis, y_axis, x, y, color]);
    graph
}

fn capture(
    gpu: &GpuDevice,
    material: impl acacia_material::Material,
    graph: Option<&BakedGraph>,
    viewport: CameraViewport,
    orthographic: bool,
) -> Vec<u8> {
    let (mut app, target, camera, _) = world_space_app(gpu, 1, material, NO_EXTRA);
    if orthographic {
        super::super::jitter::look_orthographically(&mut app, camera);
    }
    app.world
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .set_viewport(viewport)
        .expect("valid viewport");
    app.world
        .resource_mut::<AcaciaRenderer>()
        .set_feature_enabled("acacia::world_sprites", false);
    if let Some(graph) = graph {
        let material = MaterialId(graph.load(&mut app));
        retarget(&mut app, material);
    }
    fill_green(&app, &target, gpu);
    render(&mut app, &target, gpu)
}

fn at(pixels: &[u8], x: u32, y: u32) -> [u8; 4] {
    let start = ((y * SIZE + x) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

#[test]
fn screen_position_is_normalized_y_down_in_each_camera_viewport() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let graph = bake_graph(&screen_graph(), AlphaMode::Opaque);
    for orthographic in [false, true] {
        for (viewport, [left, top, width, height]) in [
            (CameraViewport::default(), [0, 0, 64, 64]),
            (
                CameraViewport {
                    x: 0.25,
                    y: 0.125,
                    width: 0.5,
                    height: 0.75,
                },
                [16, 8, 32, 48],
            ),
        ] {
            let got = capture(&gpu, UnlitMaterial::default(), Some(&graph), viewport, orthographic);
            let mut sampled = Vec::new();
            // All four samples lie inside the box for both projections. The
            // expected material colour comes from viewport-local pixel centres,
            // independently of the clip-space calculation in the graph.
            for x in [left + width * 5 / 16, left + width * 13 / 32] {
                for y in [top + height * 7 / 16, top + height * 9 / 16] {
                    let uv = [(x - left) as f32 + 0.5, (y - top) as f32 + 0.5];
                    let expected =
                        Color::from_linear(Vector4::new(uv[0] / width as f32, uv[1] / height as f32, 0.0, 1.0));
                    let material = UnlitMaterial::default().with_base_color(expected);
                    let reference = capture(&gpu, material, None, viewport, orthographic);
                    let want = at(&reference, x, y);
                    assert!(
                        want[0] > 0 && want[1] > 0 && want[2] == 0,
                        "sample must land on the reference box: {want:?}"
                    );
                    assert_eq!(
                        at(&got, x, y),
                        want,
                        "orthographic={orthographic}, viewport={viewport:?}, pixel=({x},{y})"
                    );
                    sampled.push(at(&got, x, y));
                }
            }
            assert!(sampled[0][1] < sampled[1][1], "y must increase down the screen");
            assert!(sampled[0][0] < sampled[2][0], "x must increase to the right");
        }
    }
}

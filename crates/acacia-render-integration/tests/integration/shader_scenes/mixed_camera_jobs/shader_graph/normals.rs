use super::super::surface_lighting::sun;
use super::*;
use acacia_core::{TextureColorSpace, VariableScope};
use acacia_ecs::engine::world_transform_3d;
use acacia_ecs::{Active, Entity, WorldTransform3D};
use acacia_graph::{EdgeId, GraphDocument, GraphEdge, GraphEndpoint, descriptor};
use acacia_graph::{GraphAssetValue, GraphNode, GraphVariable, VariableId};
use acacia_image::{ImageFormat, Texture, engine::texture_new};
use acacia_light3d::DirectionalLight3D;
use acacia_loader::Handle;
use acacia_render3d::MeshRenderer;
use acacia_shader::shader_graph_node_kinds;
use acacia_shader_test_support::{graph_authoring::bake_graph_with_textures, loaded};
use glam::{Quat, Vec3};
use std::collections::HashMap;
use std::f32::consts::PI;

fn node(kind: &str) -> GraphNode {
    shader_graph_node_kinds()
        .into_iter()
        .find(|entry| entry.reference.key.as_str() == kind)
        .unwrap()
        .instantiate([0.0, 0.0], None)
        .unwrap()
}

fn connect(graph: &mut GraphDocument, from: &GraphNode, output: usize, to: &GraphNode, input: usize) {
    graph.edges.push(GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_VALUE).unwrap(),
        from: GraphEndpoint {
            node: from.id,
            port: Some(from.ports[output].id),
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

fn normal_map() -> Handle<Texture> {
    let texels = vec![
        190, 150, 225, 255, 155, 200, 220, 255, 205, 170, 215, 255, 175, 210, 205, 255,
    ];
    loaded(texture_new(2, 2, ImageFormat::Rgba8, texels, Vec::new()))
}

fn normal_graph(texture: &Handle<Texture>, scale: f32) -> GraphDocument {
    let mut graph = graph_of(
        Keys::NODE_OUTPUT_PBR,
        &[
            (ALBEDO, color([0.6, 0.3, 0.2])),
            (METALLIC, GraphValue::F64(0.25)),
            (ROUGHNESS, GraphValue::F64(0.5)),
        ],
    );
    let output = graph.nodes.last().unwrap().clone();
    let variable = VariableId::new();
    graph.variables.push(GraphVariable {
        id: variable,
        name: "Normal Map".into(),
        data_type: descriptor(Keys::TYPE_TEXTURE_2D).unwrap(),
        scope: VariableScope::Input,
        default_value: Some(GraphValue::Asset(GraphAssetValue {
            asset: texture.id(),
            expected: None,
        })),
        order: 0,
        extensions: [(Keys::TEXTURE_COLOR_SPACE.into(), "linear".into())].into(),
    });
    let mut parameter = node(Keys::NODE_CONSTANT_COLOR);
    parameter.kind = descriptor(Keys::NODE_PARAMETER).unwrap();
    parameter.properties.clear();
    parameter.properties.insert(
        descriptor(Keys::PROPERTY_VARIABLE).unwrap().key,
        GraphValue::Variable(variable),
    );
    parameter.ports[0].definition = descriptor(Keys::PORT_PARAMETER_VALUE).unwrap();
    parameter.ports[0].data_type = descriptor(Keys::TYPE_TEXTURE_2D).unwrap();
    let sample = node(Keys::NODE_SAMPLE_TEXTURE_2D);
    let mut unpack = node(Keys::NODE_NORMAL_UNPACK);
    unpack.ports[1].default_value = Some(GraphValue::F64(0.5));
    let mut strength = node(Keys::NODE_NORMAL_STRENGTH);
    strength.ports[1].default_value = Some(GraphValue::F64(f64::from(scale) * 2.0));
    let world = node(Keys::NODE_TANGENT_TO_WORLD);
    connect(&mut graph, &parameter, 0, &sample, 0);
    connect(&mut graph, &sample, 2, &unpack, 0);
    connect(&mut graph, &unpack, 2, &strength, 0);
    connect(&mut graph, &strength, 2, &world, 0);
    connect(&mut graph, &world, 1, &output, 1);
    graph.nodes.extend([parameter, sample, unpack, strength, world]);
    graph
}

fn angled_sun(app: &mut App) {
    sun(app);
    let mut lights = Vec::new();
    app.world
        .query_each::<(Entity, &DirectionalLight3D), Active, ()>(|(id, _)| lights.push(id));
    for id in lights {
        let rotation = Quat::from_rotation_y(PI + 0.45) * Quat::from_rotation_x(0.25);
        *app.world.get_component_mut::<WorldTransform3D>(id).unwrap() =
            world_transform_3d(Vec3::ZERO, rotation, Vec3::ONE);
    }
}

fn mirrored(app: &mut App) {
    angled_sun(app);
    // A mirror reverses winding. The two-sided pass flips its visible back
    // face's normal, so light that side as well to exercise the mapped basis.
    let light = app.world.spawn();
    app.world.add_component(
        light,
        DirectionalLight3D::default()
            .with_intensity(1.0 / default_pre_exposure())
            .unwrap()
            .with_casts_shadows(false),
    );
    let rotation = Quat::from_rotation_y(-0.4) * Quat::from_rotation_x(0.3);
    app.world
        .add_component(light, world_transform_3d(Vec3::ZERO, rotation, Vec3::ONE));
    let mut meshes = Vec::new();
    app.world
        .query_each::<(Entity, &MeshRenderer), Active, ()>(|(id, _)| meshes.push(id));
    for id in meshes {
        let mut transform = app.world.get_component_mut::<WorldTransform3D>(id).unwrap();
        if transform.position().z == 10.0 {
            let rotation = Quat::from_rotation_z(0.3) * Quat::from_rotation_y(0.15);
            let scale = transform.scale() * Vec3::new(-1.0, 1.0, 1.0);
            *transform = world_transform_3d(transform.position(), rotation, scale);
        }
    }
}

#[test]
fn a_normal_mapped_pbr_graph_matches_the_builtin_material() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let normal = normal_map();
    let disabled = ["acacia::world_sprites"];
    let material = PbrMaterial::default()
        .with_base_color(Color::from_linear(glam::Vec4::new(0.6, 0.3, 0.2, 1.0)))
        .with_metallic(0.25)
        .with_roughness(0.5)
        .with_normal_texture(Some(normal.clone()))
        .with_double_sided(true);
    for (scene, setup) in [angled_sun as fn(&mut App), mirrored].into_iter().enumerate() {
        let extra = Extra { registries: &[], setup };
        let flat = material.clone().with_normal_texture(None);
        let flat_pixels = world_space_pixels(&gpu, 1, &flat, None, &disabled, extra);
        let mut last = None;
        for scale in [0.0, 0.5, 1.75] {
            let reference = material.clone().with_normal_scale(scale);
            let want = world_space_pixels(&gpu, 1, &reference, None, &disabled, extra);
            if scale == 0.0 {
                assert_eq!(want, flat_pixels);
            } else {
                assert_ne!(
                    want[1], flat_pixels[1],
                    "scene {scene}: the normal map must affect the box at strength {scale}"
                );
            }
            if let Some(previous) = last {
                assert_ne!(want[1], previous, "strength must affect the box");
            }
            last = Some(want[1]);
            let mut graph = bake_graph_with_textures(
                &gpu,
                &normal_graph(&normal, scale),
                AlphaMode::Opaque,
                HashMap::from([("Normal Map".into(), normal.clone())]),
            );
            graph.material.double_sided = true;
            assert_eq!(
                graph
                    .material
                    .reflection()
                    .unwrap()
                    .texture("Normal Map")
                    .unwrap()
                    .color_space,
                TextureColorSpace::Linear
            );
            assert_eq!(
                graph_pixels(&gpu, 1, &graph, &disabled, extra),
                want,
                "scene {scene}: normal strength {scale}"
            );
        }
    }
}

fn vector(value: Vec3) -> GraphNode {
    let mut node = node(Keys::NODE_CONSTANT_VEC3);
    node.properties.insert(
        descriptor(Keys::PROPERTY_VALUE).unwrap().key,
        GraphValue::Vec3(value.to_array().map(f64::from)),
    );
    node
}

#[test]
fn reoriented_normal_blending_matches_the_base_to_detail_rotation() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let tilted = Vec3::new(0.3, -0.2, 0.8).normalize();
    let detail = Vec3::new(-0.2, 0.4, 0.7).normalize();
    for (base, detail) in [
        (Vec3::Z, detail),
        (tilted, Vec3::Z),
        (tilted, detail),
        (-Vec3::Z, Vec3::Z),
    ] {
        let expected = Quat::from_rotation_arc(Vec3::Z, base) * detail;
        let rgb = expected * 0.5 + Vec3::splat(0.5);
        let material =
            UnlitMaterial::default().with_base_color(Color::from_linear(glam::Vec4::new(rgb.x, rgb.y, rgb.z, 1.0)));
        let want = world_space_pixels(&gpu, 1, &material, None, &[], NO_EXTRA);
        let mut document = graph_of(Keys::NODE_OUTPUT_UNLIT, &[]);
        let output = document.nodes[0].clone();
        let base_node = vector(base);
        let detail_node = vector(detail);
        let blend = node(Keys::NODE_NORMAL_BLEND);
        let mut scale = node(Keys::NODE_MULTIPLY);
        scale.ports[1].default_value = Some(GraphValue::F64(0.5));
        let mut offset = node(Keys::NODE_ADD);
        offset.ports[1].default_value = Some(GraphValue::F64(0.5));
        connect(&mut document, &base_node, 0, &blend, 0);
        connect(&mut document, &detail_node, 0, &blend, 1);
        connect(&mut document, &blend, 2, &scale, 0);
        connect(&mut document, &scale, 2, &offset, 0);
        connect(&mut document, &offset, 2, &output, 0);
        document.nodes.extend([base_node, detail_node, blend, scale, offset]);
        let graph = bake_graph(&gpu, &document, AlphaMode::Opaque);
        assert_eq!(
            graph_pixels(&gpu, 1, &graph, &[], NO_EXTRA),
            want,
            "base {base:?}, detail {detail:?}"
        );
    }
}

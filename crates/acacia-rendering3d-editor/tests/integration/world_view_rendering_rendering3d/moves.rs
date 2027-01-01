//! Editing nodes of the shown world in place draws what loading the world again does.

use acacia_core::{AssetId, Matrix4x4};
use acacia_ecs::IncludeInactive;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_editor_test_support::world_view::{TEST_CAPTURE_TIMEOUT, node_3d, test_world};
use acacia_light3d::{ReflectionProbe, ReflectionProbeMode};
use acacia_line::TrailRenderer;
use acacia_mesh::{cube_mesh, encode_mesh};
use acacia_node::{NodeData, NodeFile};
use acacia_render::TextRenderer;
use acacia_render3d::InstancedMeshRenderer;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::asset_hydration::{
    configure_import_store, material_artifact, record_import_output,
};
use acacia_rendering_editor::viewport::test_support::moves::{assert_an_edit_draws_as_a_reload, edited_nodes};
use glam::Quat;
use uuid::Uuid;

const LIT: &str = "type = \"acacia.material.pbrmaterial\"\n\nbase_color = [0.9, 0.4, 0.2, 1.0]\n";

/// A project holding a cube and a lit material, and nodes that use them.
struct Scene {
    project: tempfile::TempDir,
    mesh: AssetId,
    material: AssetId,
}

impl Scene {
    fn new() -> Self {
        crate::initialize_editor_registry();
        let project = tempfile::tempdir().unwrap();
        let (mesh, material) = (AssetId::new(), AssetId::new());
        let cube = encode_mesh(&cube_mesh()).unwrap();
        record_import_output(project.path(), mesh, &cube, "acacia.mesh.mesh");
        record_import_output(
            project.path(),
            material,
            &material_artifact(LIT),
            "acacia.material.pbrmaterial",
        );
        Self {
            project,
            mesh,
            material,
        }
    }

    fn view(&self) -> ViewportRenderer {
        let mut view = ViewportRenderer::new(128, 128);
        configure_import_store(&mut view, self.project.path());
        view
    }

    fn cube(&self, position: [f32; 3], scale: [f32; 3]) -> NodeData {
        let mut node = node_3d(Uuid::new_v4(), position);
        node.transform_3d.as_mut().unwrap().scale = scale;
        node.components
            .insert("MeshFilter".into(), table(&format!("Mesh = \"{}\"", self.mesh)));
        node.components.insert(
            "MeshRenderer".into(),
            table(&format!("Material = \"{}\"", self.material)),
        );
        node
    }

    fn floor(&self) -> NodeData {
        self.cube([0.0, -0.2, 0.0], [2.0, 0.05, 2.0])
    }

    /// Check that the shadow node `caster` casts is in the picture.
    fn assert_shows_the_shadow(&self, nodes: &[NodeData], caster: usize) {
        let mut nodes = nodes.to_vec();
        let pictures = ["On", "Off"].map(|mode| {
            let renderer = nodes[caster].components.get_mut("MeshRenderer").unwrap();
            let acacia_binary::Value::Table(fields) = renderer else {
                panic!("a component is a table");
            };
            fields.insert("ShadowCastingMode".into(), acacia_binary::Value::String(mode.into()));
            let mut view = self.view();
            view.reload_world(&test_world(nodes.clone())).unwrap();
            view.capture_frame(ViewportSurfaceKind::EditorWorld, TEST_CAPTURE_TIMEOUT)
                .unwrap()
        });
        let [with, without] = pictures.map(|picture| picture.as_chunks::<4>().0.to_vec());
        let shaded = with.iter().zip(&without).filter(|(with, without)| with != without);
        assert!(shaded.count() > 100, "the shadow is in the picture");
    }

    /// Compare the picture after `change` moves nodes of `nodes`.
    fn assert_move(&self, nodes: Vec<NodeData>, change: impl FnOnce(&mut [NodeData])) {
        self.assert_move_on(ViewportSurfaceKind::EditorWorld, nodes, change, |_| {});
    }

    fn assert_move_on(
        &self,
        surface: ViewportSurfaceKind,
        nodes: Vec<NodeData>,
        change: impl FnOnce(&mut [NodeData]),
        settle: impl FnMut(&mut ViewportRenderer),
    ) {
        let before = test_world(nodes);
        let mut moved = before.clone();
        change(&mut moved.nodes);
        assert_an_edit_draws_as_a_reload(|| self.view(), &before, &moved, surface, settle);
    }
}

fn table(source: &str) -> acacia_binary::Value {
    toml::from_str(source).unwrap()
}

fn sun() -> NodeData {
    let mut node = node_3d(Uuid::new_v4(), [0.0, 3.0, 0.0]);
    turn(&mut node, Quat::from_rotation_x(1.1));
    node.components.insert("DirectionalLight3D".into(), table(""));
    node
}

fn place(node: &mut NodeData, position: [f32; 3]) {
    node.transform_3d.as_mut().unwrap().position = position;
}

fn turn(node: &mut NodeData, rotation: Quat) {
    node.transform_3d.as_mut().unwrap().rotation = rotation.to_array();
}

#[test]
fn a_moved_turned_and_scaled_mesh() {
    let scene = Scene::new();
    let nodes = vec![scene.floor(), sun(), scene.cube([0.0; 3], [0.2; 3])];
    scene.assert_move(nodes, |nodes| {
        place(&mut nodes[2], [0.3, 0.1, -0.2]);
        turn(&mut nodes[2], Quat::from_rotation_y(0.7));
        nodes[2].transform_3d.as_mut().unwrap().scale = [0.3, 0.1, 0.2];
    });
}

#[test]
fn several_meshes_moved_together() {
    let scene = Scene::new();
    let nodes = vec![
        scene.floor(),
        sun(),
        scene.cube([0.0; 3], [0.2; 3]),
        scene.cube([0.4, 0.0, 0.0], [0.1; 3]),
    ];
    scene.assert_move(nodes, |nodes| {
        place(&mut nodes[2], [0.0, 0.0, 0.3]);
        place(&mut nodes[3], [0.4, 0.0, 0.3]);
    });
}

#[test]
fn a_child_under_a_moved_parent() {
    let scene = Scene::new();
    let parent = node_3d(Uuid::new_v4(), [0.0; 3]);
    let mut child = scene.cube([0.2, 0.0, 0.0], [0.2; 3]);
    child.parent = Some(parent.id);
    scene.assert_move(vec![scene.floor(), sun(), parent, child], |nodes| {
        place(&mut nodes[2], [0.0, 0.2, 0.2]);
        turn(&mut nodes[2], Quat::from_rotation_y(1.2));
    });
}

#[test]
fn a_mesh_scaled_to_nothing() {
    let scene = Scene::new();
    let nodes = vec![scene.floor(), sun(), scene.cube([0.0; 3], [0.2; 3])];
    scene.assert_move(nodes, |nodes| {
        nodes[2].transform_3d.as_mut().unwrap().scale = [0.0; 3];
    });
}

#[test]
fn a_turned_sun() {
    let scene = Scene::new();
    let nodes = vec![scene.floor(), sun(), scene.cube([0.0, 0.1, 0.0], [0.2; 3])];
    scene.assert_move(nodes, |nodes| turn(&mut nodes[1], Quat::from_rotation_x(2.2)));
}

#[test]
fn a_moved_point_light_and_the_shadow_it_casts() {
    let scene = Scene::new();
    let mut lamp = node_3d(Uuid::new_v4(), [0.0, 1.5, -0.8]);
    lamp.components
        .insert("PointLight3D".into(), table("intensity = 1000000.0"));
    let nodes = vec![scene.floor(), lamp, scene.cube([0.0, 0.1, 0.0], [0.2; 3])];
    scene.assert_shows_the_shadow(&nodes, 2);
    scene.assert_move(nodes, |nodes| place(&mut nodes[1], [-0.8, 1.2, 0.2]));
}

#[test]
fn a_moved_and_turned_spot_light_and_the_shadow_it_casts() {
    let scene = Scene::new();
    let mut spot = node_3d(Uuid::new_v4(), [0.0, 1.5, -0.8]);
    turn(&mut spot, Quat::from_rotation_x(1.1));
    spot.components
        .insert("SpotLight3D".into(), table("intensity = 1000000.0"));
    let nodes = vec![scene.floor(), spot, scene.cube([0.0, 0.1, 0.0], [0.2; 3])];
    scene.assert_shows_the_shadow(&nodes, 2);
    scene.assert_move(nodes, |nodes| {
        place(&mut nodes[1], [-0.3, 1.2, -0.6]);
        turn(&mut nodes[1], Quat::from_rotation_x(1.2));
    });
}

#[test]
fn a_mesh_moved_under_a_light_and_its_shadow() {
    let scene = Scene::new();
    let mut lamp = node_3d(Uuid::new_v4(), [0.0, 1.5, -0.8]);
    lamp.components
        .insert("PointLight3D".into(), table("intensity = 1000000.0"));
    let nodes = vec![scene.floor(), lamp, scene.cube([0.0, 0.1, 0.0], [0.2; 3])];
    scene.assert_move(nodes, |nodes| place(&mut nodes[2], [0.3, 0.1, 0.1]));
}

#[test]
fn a_moved_camera_in_the_game_view() {
    let scene = Scene::new();
    let mut camera = node_3d(Uuid::new_v4(), [0.0, 0.0, -1.5]);
    camera.components.insert("Camera3D".into(), table(""));
    let nodes = vec![scene.floor(), sun(), scene.cube([0.0; 3], [0.2; 3]), camera];
    scene.assert_move_on(
        ViewportSurfaceKind::RuntimeGameView,
        nodes,
        |nodes| {
            place(&mut nodes[3], [0.3, 0.2, -1.2]);
            turn(&mut nodes[3], Quat::from_rotation_y(0.15));
        },
        |_| {},
    );
}

#[test]
fn a_mesh_moved_in_front_of_a_game_camera() {
    let scene = Scene::new();
    let mut camera = node_3d(Uuid::new_v4(), [0.0, 0.0, -1.5]);
    camera.components.insert("Camera3D".into(), table(""));
    let nodes = vec![scene.floor(), sun(), scene.cube([0.0; 3], [0.2; 3]), camera];
    scene.assert_move_on(
        ViewportSurfaceKind::RuntimeGameView,
        nodes,
        |nodes| place(&mut nodes[2], [0.3, 0.1, 0.2]),
        |_| {},
    );
}

#[test]
fn world_text() {
    let scene = Scene::new();
    let mut label = node_3d(Uuid::new_v4(), [0.0; 3]);
    label
        .components
        .insert("TextRenderer".into(), table("Text = \"MOVED\"\nFontSize = 40.0"));
    scene.assert_move_on(
        ViewportSurfaceKind::EditorWorld,
        vec![label],
        |nodes| place(&mut nodes[0], [0.1, 0.2, 0.0]),
        |view| edit_every::<TextRenderer>(view, |text| assert_eq!(text.text(), "MOVED")),
    );
}

/// The outline and the gizmo a selected node gets.
#[test]
fn a_selected_mesh_with_its_outline_and_gizmo() {
    let scene = Scene::new();
    let cube = scene.cube([0.0; 3], [0.2; 3]);
    let selected = cube.id.to_string();
    scene.assert_move_on(
        ViewportSurfaceKind::EditorWorld,
        vec![scene.floor(), sun(), cube],
        |nodes| place(&mut nodes[2], [0.2, 0.0, -0.2]),
        |view| view.set_selection(std::slice::from_ref(&selected)),
    );
}

/// Give `node` the component `name` with the fields `source` holds.
fn set(node: &mut NodeData, name: &str, source: &str) {
    node.components.insert(name.into(), table(source));
}

/// Write `field` over that of the component `name`, which `node` has.
fn set_field(node: &mut NodeData, name: &str, field: &str, value: impl Into<acacia_binary::Value>) {
    let fields = node.components.get_mut(name).unwrap().as_table_mut().unwrap();
    fields.insert(field.into(), value.into());
}

fn turn_off(node: &mut NodeData, name: &str) {
    let component = node.components.get_mut(name).unwrap().as_table_mut().unwrap();
    acacia_node::set_component_table_enabled(component, false);
}

#[test]
fn an_edited_sun() {
    let scene = Scene::new();
    let nodes = || vec![scene.floor(), sun(), scene.cube([0.0, 0.1, 0.0], [0.2; 3])];
    scene.assert_move(nodes(), |nodes| {
        set(&mut nodes[1], "DirectionalLight3D", "color = [1.0, 0.1, 0.1]");
    });
    scene.assert_move(nodes(), |nodes| {
        set(&mut nodes[1], "DirectionalLight3D", "casts_shadows = false");
    });
    scene.assert_move(nodes(), |nodes| turn_off(&mut nodes[1], "DirectionalLight3D"));
}

#[test]
fn edited_lamps_and_the_shadows_they_cast() {
    let scene = Scene::new();
    for (light, edits) in [
        (
            "PointLight3D",
            [
                "intensity = 400000.0",
                "intensity = 1000000.0\nrange = 1.7",
                "intensity = 1000000.0\ncasts_shadows = false",
            ],
        ),
        (
            "SpotLight3D",
            [
                "intensity = 400000.0",
                "intensity = 1000000.0\ninner_angle = 0.1\nouter_angle = 0.2",
                "intensity = 1000000.0\ncasts_shadows = false",
            ],
        ),
        (
            "RectLight",
            [
                "intensity = 400000.0",
                "intensity = 1000000.0\nsize = [0.2, 3.0]",
                "intensity = 1000000.0\ncolor = [0.1, 1.0, 0.1]",
            ],
        ),
        (
            "DiscLight",
            [
                "intensity = 400000.0",
                "intensity = 1000000.0\nradius = 2.0",
                "intensity = 1000000.0\ncolor = [0.1, 1.0, 0.1]",
            ],
        ),
    ] {
        let mut lamp = node_3d(Uuid::new_v4(), [0.0, 1.5, -0.8]);
        turn(&mut lamp, Quat::from_rotation_x(1.1));
        set(&mut lamp, light, "intensity = 1000000.0");
        let nodes = vec![scene.floor(), lamp, scene.cube([0.0, 0.1, 0.0], [0.2; 3])];
        for edit in edits {
            scene.assert_move(nodes.clone(), |nodes| set(&mut nodes[1], light, edit));
        }
        scene.assert_move(nodes, |nodes| turn_off(&mut nodes[1], light));
    }
}

#[test]
fn an_edited_mesh_renderer() {
    let scene = Scene::new();
    let other = AssetId::new();
    record_import_output(
        scene.project.path(),
        other,
        &material_artifact(&LIT.replace("0.9, 0.4, 0.2", "0.1, 0.2, 0.9")),
        "acacia.material.pbrmaterial",
    );
    let nodes = || vec![scene.floor(), sun(), scene.cube([0.0, 0.1, 0.0], [0.2; 3])];
    scene.assert_move(nodes(), |nodes| {
        set_field(&mut nodes[2], "MeshRenderer", "ShadowCastingMode", "Off".to_owned());
    });
    scene.assert_move(nodes(), |nodes| {
        set_field(&mut nodes[2], "MeshRenderer", "Material", other.to_string());
    });
    scene.assert_move(nodes(), |nodes| turn_off(&mut nodes[2], "MeshRenderer"));
}

#[test]
fn an_edited_mesh_filter() {
    let scene = Scene::new();
    let other = AssetId::new();
    let mut flat = cube_mesh();
    for position in acacia_mesh::engine::positions_mut(&mut flat) {
        position[1] *= 0.1;
    }
    let flat = encode_mesh(&flat).unwrap();
    record_import_output(scene.project.path(), other, &flat, "acacia.mesh.mesh");
    let nodes = vec![scene.floor(), sun(), scene.cube([0.0, 0.1, 0.0], [0.2; 3])];
    scene.assert_move(nodes, |nodes| {
        set_field(&mut nodes[2], "MeshFilter", "Mesh", other.to_string());
        place(&mut nodes[2], [0.2, 0.1, 0.0]);
    });
}

#[test]
fn edited_world_text() {
    let scene = Scene::new();
    for edit in ["Text = \"EDIT\"\nFontSize = 40.0", "Text = \"TEXT\"\nFontSize = 20.0"] {
        let mut label = node_3d(Uuid::new_v4(), [0.0; 3]);
        set(&mut label, "TextRenderer", "Text = \"TEXT\"\nFontSize = 40.0");
        scene.assert_move(vec![label], |nodes| set(&mut nodes[0], "TextRenderer", edit));
    }
}

/// The marker of an inactive node, on a mesh, a light and the parent of both.
#[test]
fn nodes_turned_off() {
    let scene = Scene::new();
    let parent = node_3d(Uuid::new_v4(), [0.0; 3]);
    let mut lamp = node_3d(Uuid::new_v4(), [0.0, 1.5, -0.8]);
    set(&mut lamp, "PointLight3D", "intensity = 1000000.0");
    let mut cube = scene.cube([0.0, 0.1, 0.0], [0.2; 3]);
    lamp.parent = Some(parent.id);
    cube.parent = Some(parent.id);
    let nodes = vec![scene.floor(), sun(), parent, lamp, cube];
    for node in 2..5 {
        scene.assert_move(nodes.clone(), |nodes| {
            set(&mut nodes[node], acacia_editor::state::DISABLED_COMPONENT_KEY, "");
        });
    }
}

#[test]
fn a_light_and_a_mesh_edited_in_front_of_a_game_camera() {
    let scene = Scene::new();
    let mut camera = node_3d(Uuid::new_v4(), [0.0, 0.0, -1.5]);
    set(&mut camera, "Camera3D", "");
    let nodes = vec![scene.floor(), sun(), scene.cube([0.0; 3], [0.2; 3]), camera];
    scene.assert_move_on(
        ViewportSurfaceKind::RuntimeGameView,
        nodes,
        |nodes| {
            set(&mut nodes[1], "DirectionalLight3D", "color = [1.0, 0.1, 0.1]");
            set_field(&mut nodes[2], "MeshRenderer", "ShadowCastingMode", "Off".to_owned());
        },
        |_| {},
    );
}

/// A camera keeps the exposure it adapted to, and a probe what it captured,
/// so an edit of either loads the world again.
#[test]
fn a_component_that_keeps_earlier_frames_is_left_to_a_reload() {
    let scene = Scene::new();
    for name in ["Camera3D", "ReflectionProbe", "TrailRenderer", "InstancedMeshRenderer"] {
        let mut node = node_3d(Uuid::new_v4(), [0.0; 3]);
        set(&mut node, name, "");
        let before = test_world(vec![node]);
        let mut view = scene.view();
        view.reload_world(&before).unwrap();
        assert!(!view.edit_nodes(&before.nodes), "{name}");
    }
}

/// Has a view gather something of the scene.
type Gather = fn(&mut ViewportRenderer);

/// What a probe captured of the scene, the path of a trail and the motion of
/// instances are all from before the move, so the world is loaded again.
#[test]
fn what_components_gathered_is_left_to_a_reload() {
    let scene = Scene::new();
    let mut many = node_3d(Uuid::new_v4(), [0.0; 3]);
    many.components.insert(
        "InstancedMeshRenderer".into(),
        table(&format!("Mesh = \"{}\"\nMaterial = \"{}\"", scene.mesh, scene.material)),
    );
    let mut probe = node_3d(Uuid::new_v4(), [0.0; 3]);
    probe.components.insert("ReflectionProbe".into(), table(""));
    let before = test_world(vec![probe, many, scene.cube([0.0; 3], [0.2; 3])]);
    let mut moved: NodeFile = before.clone();
    place(&mut moved.nodes[2], [0.3, 0.0, 0.0]);
    let moves = edited_nodes(&before, &moved);
    let mut view = scene.view();
    let gather: [(&str, Gather); 3] = [
        ("a probe that captures the scene", |view| {
            edit_every::<ReflectionProbe>(view, |probe| probe.set_mode(ReflectionProbeMode::Realtime));
        }),
        ("instances a script filled in", |view| {
            edit_every::<InstancedMeshRenderer>(view, |many| many.set_transforms(&[Matrix4x4::IDENTITY]).unwrap());
        }),
        ("a trail", |view| {
            let entity = view.world_entities[0];
            view.app.world.add_component(entity, TrailRenderer::default());
        }),
    ];
    for (what, gather) in gather {
        view.reload_world(&before).unwrap();
        assert!(view.edit_nodes(&moves), "as authored");
        gather(&mut view);
        assert!(!view.edit_nodes(&moves), "{what}");
    }
}

/// Edit every `T` of the view's world, of which there must be one.
fn edit_every<T: 'static>(view: &mut ViewportRenderer, mut edit: impl FnMut(&mut T)) {
    let mut entities = Vec::new();
    view.app
        .world
        .for_each_instance::<T>(IncludeInactive, |entity, _| entities.push(entity));
    assert!(!entities.is_empty(), "the world has the component");
    for entity in entities {
        edit(&mut view.app.world.get_component_mut::<T>(entity).unwrap());
    }
}

use std::collections::HashMap;

use acacia_audio::{AudioSource2D, AudioSource3D, AudioSourceSettings, DirectionalCone};
use acacia_binary::{Table, Value};
use acacia_core::Entity;
use acacia_ecs::{GlobalTransform2D, GlobalTransform3D, World};
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_host::world_view::extensions::{WorldViewInfo, WorldViewProjection};
use acacia_editor_host::world_view::geometry::CIRCLE_SEGMENTS;
use acacia_editor_theme::viewport::ViewportPalette;
use glam::Mat4;

use super::*;

const SCALE: f64 = 2.0;

/// A view that draws a world point at its X and Y, as buffer pixels.
struct Flat;

impl WorldViewProjection for Flat {
    fn rect_2d(&self) -> Option<[f32; 4]> {
        None
    }
    fn view_projection_3d(&self) -> Mat4 {
        Mat4::IDENTITY
    }
    fn screen_camera_preview_rect(&self) -> Option<(Entity, [u32; 4])> {
        None
    }
    fn screen_camera_rect(&self, _: Entity) -> Option<[u32; 4]> {
        None
    }
    fn viewport_frame_rect(&self) -> Option<[u32; 4]> {
        None
    }
    fn screen_point(&self, world: Vec3) -> Option<[f32; 2]> {
        Some([world.x, world.y])
    }
}

/// One screen line a guide drew.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Line {
    from: Vec2,
    to: Vec2,
    width: f32,
    color: [u8; 4],
}

/// A painter that keeps the screen lines it is given and shows the gizmo
/// groups `shows` says.
struct Recording {
    shows: bool,
    lines: Vec<Line>,
}

impl WorldViewGuidePainter for Recording {
    fn shows(&self, kind: GizmoKind) -> bool {
        kind == GizmoKind::Audio && self.shows
    }
    fn rectangle_2d(&mut self, _: [f32; 4], _: &GlobalTransform2D, _: Vec2, _: [u8; 4]) {}
    fn rectangle_3d(&mut self, _: &GlobalTransform3D, _: Vec2, _: Mat4, _: [u8; 4]) {}
    fn segment_3d(&mut self, _: Vec3, _: Vec3, _: Mat4, _: [u8; 4]) {}
    fn screen_rectangle(&mut self, _: [u32; 4], _: [u8; 4]) {}
    fn screen_line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: [u8; 4]) {
        self.lines.push(Line {
            from: Vec2::from_array(from),
            to: Vec2::from_array(to),
            width,
            color,
        });
    }
    fn screen_disc(&mut self, _: [f32; 2], _: f32, _: [u8; 4]) {}
    fn screen_ring(&mut self, _: [f32; 2], _: f32, _: f32, _: [u8; 4]) {}
}

/// The info color at the near and the far opacity.
fn near_color() -> [u8; 4] {
    rgba_u8(with_alpha(ViewportPalette::from_theme().info, NEAR_ALPHA))
}

fn far_color() -> [u8; 4] {
    rgba_u8(with_alpha(ViewportPalette::from_theme().info, FAR_ALPHA))
}

/// A source 2 near and 10 far, with a cone 60 degrees inner and 120 outer
/// when `cone`.
fn settings(cone: bool) -> AudioSourceSettings {
    AudioSourceSettings {
        min_distance: 2.0,
        max_distance: 10.0,
        cone: cone.then_some(DirectionalCone {
            inner_angle: 60.0,
            outer_angle: 120.0,
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// The World View's app with the source stage applied.
fn world() -> World {
    let mut app = App::new();
    app.add_plugin(acacia_node::NodePlugin);
    register_sources(&mut app);
    app.world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    app.world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    app.world
}

struct Scene {
    world: World,
    nodes: HashMap<Entity, String>,
}

impl Scene {
    fn new() -> Self {
        Self {
            world: world(),
            nodes: HashMap::new(),
        }
    }

    fn source_3d(&mut self, node: &str, position: Vec3, rotation: Quat, cone: bool) -> Entity {
        let entity = self.world.spawn();
        self.world.add_component(
            entity,
            GlobalTransform3D {
                position,
                rotation,
                scale: Vec3::ONE,
            },
        );
        self.world.add_component(
            entity,
            AudioSource3D {
                settings: settings(cone),
            },
        );
        self.nodes.insert(entity, node.to_owned());
        entity
    }

    fn source_2d(&mut self, node: &str, position: Vec2, rotation: f32) -> Entity {
        let entity = self.world.spawn();
        self.world.add_component(
            entity,
            GlobalTransform2D {
                position,
                rotation,
                scale: Vec2::ONE,
            },
        );
        self.world.add_component(
            entity,
            AudioSource2D {
                settings: settings(true),
            },
        );
        self.nodes.insert(entity, node.to_owned());
        entity
    }

    /// The lines the guide draws with `selection` in `view_mode` while the
    /// audio gizmos show or not.
    fn draw(&self, selection: &[&str], view_mode: ViewportViewMode, shows: bool) -> Vec<Line> {
        let selection: Vec<String> = selection.iter().map(|node| (*node).to_owned()).collect();
        let context = WorldViewContext {
            world: &self.world,
            info: WorldViewInfo {
                width: 400,
                height: 400,
                scale_factor: SCALE,
                surface: WorldViewSurface::Editor,
                view_mode,
                navigation_overlay_visible: false,
                palette: ViewportPalette::from_theme(),
            },
            selection: &selection,
            entity_to_node: &self.nodes,
            projection: &Flat,
        };
        let mut painter = Recording {
            shows,
            lines: Vec::new(),
        };
        SourceRanges.draw_guides(&context, &mut painter);
        painter.lines
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

/// How many lines in `color` run along a circle of `radius` around
/// `center`: both their ends lie on it.
fn arcs(lines: &[Line], color: [u8; 4], center: Vec2, radius: f32) -> usize {
    lines
        .iter()
        .filter(|line| {
            line.color == color && close(line.from.distance(center), radius) && close(line.to.distance(center), radius)
        })
        .count()
}

/// Whether a line in `color` runs from `from` to `to`.
fn has_line(lines: &[Line], color: [u8; 4], from: Vec2, to: Vec2) -> bool {
    lines
        .iter()
        .any(|line| line.color == color && line.from.distance(from) < 1e-3 && line.to.distance(to) < 1e-3)
}

#[test]
fn a_selected_source_draws_its_distances_and_cone_whatever_tool_is_active() {
    let mut scene = Scene::new();
    let center = Vec3::new(1.0, 2.0, 3.0);
    scene.source_3d("source", center, Quat::IDENTITY, true);
    let lines = scene.draw(&["source"], ViewportViewMode::D3, true);

    let (near, far) = (near_color(), far_color());
    let screen = center.truncate();
    // Each reach is a sphere of three great circles, a cone rim and four
    // lines to it.
    assert_eq!(lines.len(), 2 * (4 * CIRCLE_SEGMENTS + 4));
    assert!(lines.iter().all(|line| line.width == SCALE as f32), "one logical pixel");
    assert!(lines.iter().all(|line| line.color == near || line.color == far));
    // The sphere's circle facing the view shows its whole radius.
    assert_eq!(arcs(&lines, near, screen, 2.0), CIRCLE_SEGMENTS);
    assert_eq!(arcs(&lines, far, screen, 10.0), CIRCLE_SEGMENTS);
    // The cone opens around the node's Z, toward the view: each rim is a
    // circle of the angle's sine at the cone's length, the far distance.
    let inner = 30f32.to_radians().sin() * 10.0;
    let outer = 60f32.to_radians().sin() * 10.0;
    assert_eq!(arcs(&lines, near, screen, inner), CIRCLE_SEGMENTS);
    assert_eq!(arcs(&lines, far, screen, outer), CIRCLE_SEGMENTS);
    for (color, radius) in [(near, inner), (far, outer)] {
        for edge in [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y] {
            assert!(has_line(&lines, color, screen, screen + edge * radius));
        }
    }
}

#[test]
fn the_near_reach_takes_the_info_color_at_0_9_and_the_far_reach_at_0_45() {
    assert_eq!((NEAR_ALPHA, FAR_ALPHA), (0.9, 0.45));
    let info = ViewportPalette::from_theme().info;
    for color in [near_color(), far_color()] {
        assert_eq!(color[..3], [info.red, info.green, info.blue]);
    }
}

#[test]
fn a_source_with_its_cone_off_draws_only_its_distances() {
    let mut scene = Scene::new();
    scene.source_3d("source", Vec3::ZERO, Quat::IDENTITY, false);
    let lines = scene.draw(&["source"], ViewportViewMode::D3, true);
    assert_eq!(lines.len(), 2 * 3 * CIRCLE_SEGMENTS);
    assert_eq!(arcs(&lines, near_color(), Vec2::ZERO, 2.0), CIRCLE_SEGMENTS);
    assert_eq!(arcs(&lines, far_color(), Vec2::ZERO, 10.0), CIRCLE_SEGMENTS);
}

#[test]
fn a_turned_source_opens_its_cone_along_its_own_forward() {
    let mut scene = Scene::new();
    // The node's Z turns to world +X.
    scene.source_3d(
        "source",
        Vec3::ZERO,
        Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        true,
    );
    let lines = scene.draw(&["source"], ViewportViewMode::D3, true);
    let rim = 30f32.to_radians().cos() * 10.0;
    let radius = 30f32.to_radians().sin() * 10.0;
    assert!(has_line(&lines, near_color(), Vec2::ZERO, Vec2::new(rim, radius)));
    assert!(has_line(&lines, near_color(), Vec2::ZERO, Vec2::new(rim, -radius)));
}

#[test]
fn every_selected_source_draws_and_no_other() {
    let mut scene = Scene::new();
    let first = Vec3::new(-20.0, 0.0, 0.0);
    let active = Vec3::new(20.0, 0.0, 0.0);
    let other = Vec3::new(0.0, 40.0, 0.0);
    scene.source_3d("first", first, Quat::IDENTITY, false);
    scene.source_3d("active", active, Quat::IDENTITY, false);
    scene.source_3d("other", other, Quat::IDENTITY, false);
    let lines = scene.draw(&["first", "active"], ViewportViewMode::D3, true);
    assert_eq!(lines.len(), 2 * 2 * 3 * CIRCLE_SEGMENTS);
    for center in [first, active] {
        assert_eq!(arcs(&lines, far_color(), center.truncate(), 10.0), CIRCLE_SEGMENTS);
    }
    assert_eq!(arcs(&lines, far_color(), other.truncate(), 10.0), 0);
    assert!(scene.draw(&[], ViewportViewMode::D3, true).is_empty());
}

#[test]
fn hiding_the_audio_gizmos_hides_the_ranges() {
    let mut scene = Scene::new();
    scene.source_3d("source", Vec3::ZERO, Quat::IDENTITY, true);
    scene.source_2d("source-2d", Vec2::ZERO, 0.0);
    assert!(!scene.draw(&["source"], ViewportViewMode::D3, true).is_empty());
    assert!(!scene.draw(&["source-2d"], ViewportViewMode::D2, true).is_empty());
    assert!(scene.draw(&["source"], ViewportViewMode::D3, false).is_empty());
    assert!(scene.draw(&["source-2d"], ViewportViewMode::D2, false).is_empty());
}

#[test]
fn a_2d_source_draws_its_distances_as_circles_and_its_cone_as_wedges_in_the_2d_view() {
    let mut scene = Scene::new();
    let center = Vec2::new(1.0, 2.0);
    scene.source_2d("source", center, 0.0);
    scene.source_3d("source-3d", Vec3::ZERO, Quat::IDENTITY, true);
    let lines = scene.draw(&["source", "source-3d"], ViewportViewMode::D2, true);

    let (near, far) = (near_color(), far_color());
    // Each reach is a circle and the two sides of its wedge; the 3D source
    // stays out of the 2D view.
    assert_eq!(lines.len(), 2 * (CIRCLE_SEGMENTS + 2));
    assert_eq!(arcs(&lines, near, center, 2.0), CIRCLE_SEGMENTS);
    assert_eq!(arcs(&lines, far, center, 10.0), CIRCLE_SEGMENTS);
    // The wedge opens around the node's Y out to the far distance.
    for (color, half) in [(near, 30f32), (far, 60f32)] {
        let (sin, cos) = half.to_radians().sin_cos();
        for side in [1.0, -1.0] {
            assert!(has_line(
                &lines,
                color,
                center,
                center + Vec2::new(side * sin, cos) * 10.0
            ));
        }
    }
    assert!(
        scene.draw(&["source"], ViewportViewMode::D3, true).is_empty(),
        "a 2D source stays out of the 3D view"
    );
}

#[test]
fn the_runtime_surface_draws_no_ranges() {
    let mut scene = Scene::new();
    scene.source_3d("source", Vec3::ZERO, Quat::IDENTITY, true);
    let selection = ["source".to_owned()];
    let context = WorldViewContext {
        world: &scene.world,
        info: WorldViewInfo {
            width: 400,
            height: 400,
            scale_factor: SCALE,
            surface: WorldViewSurface::Runtime,
            view_mode: ViewportViewMode::D3,
            navigation_overlay_visible: false,
            palette: ViewportPalette::from_theme(),
        },
        selection: &selection,
        entity_to_node: &scene.nodes,
        projection: &Flat,
    };
    let mut painter = Recording {
        shows: true,
        lines: Vec::new(),
    };
    SourceRanges.draw_guides(&context, &mut painter);
    assert!(painter.lines.is_empty());
}

#[test]
fn the_world_view_loads_a_node_s_2d_and_3d_sources() {
    let mut world = world();
    let mut authored = Table::new();
    authored.insert("MinDistance".into(), Value::Float(3.0));
    authored.insert("MaxDistance".into(), Value::Float(12.0));
    let authored = Value::Table(authored);
    let entity = world.spawn();
    for name in ["AudioSource3D", "AudioSource2D"] {
        let deserialize = world
            .resource::<NodeComponentRegistry>()
            .get_by_name(name)
            .unwrap_or_else(|| panic!("the World View knows {name}"))
            .deserialize_fn
            .clone();
        deserialize(&mut world, entity, &authored).expect("the source loads");
    }
    let source = world.get_component::<AudioSource3D>(entity).expect("a 3D source");
    assert_eq!((source.min_distance, source.max_distance), (3.0, 12.0));
    let source = world.get_component::<AudioSource2D>(entity).expect("a 2D source");
    assert_eq!((source.min_distance, source.max_distance), (3.0, 12.0));
}

#[test]
fn the_package_registers_the_source_stage_and_the_range_guide() {
    crate::initialize_editor_registry();
    let registry = acacia_editor_protocol::editor_registry();
    assert!(
        registry
            .entries::<WorldViewAppStage>()
            .iter()
            .any(|stage| stage.0.package == "acacia-audio")
    );
    assert!(
        registry
            .entries::<WorldViewExtensionProvider>()
            .iter()
            .any(|provider| provider.package == "acacia-audio")
    );
}

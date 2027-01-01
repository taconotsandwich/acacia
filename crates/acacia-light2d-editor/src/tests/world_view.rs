use acacia_core::engine::ToScript;
use std::collections::HashMap;

use acacia_binary::{Table, Value};
use acacia_ecs::{Entity, World, WorldTransform3D};
use acacia_editor_host::world_view::WorldView;
use acacia_editor_host::world_view::extensions::{WorldViewInfo, WorldViewProjection};
use acacia_editor_host::world_view::geometry::CIRCLE_SEGMENTS;
use acacia_editor_test_support::world_view::{node_2d, test_world};
use acacia_editor_theme::viewport::ViewportPalette;
use acacia_gizmos::{GizmoConfig, GizmoGroup};
use acacia_rendering_editor::viewport::ViewportRenderer;
use uuid::Uuid;

use super::*;

const SCALE: f64 = 2.0;

/// A view that draws a world point at its X and Y, as buffer pixels.
struct Flat;

impl WorldViewProjection for Flat {
    fn rect_2d(&self) -> Option<[f32; 4]> {
        None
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

/// A painter that keeps the screen lines it is given and shows the light
/// gizmos while `shows`.
struct Recording {
    shows: bool,
    lines: Vec<Line>,
}

impl WorldViewGuidePainter for Recording {
    fn shows(&self, kind: GizmoKind) -> bool {
        kind == GizmoKind::Light && self.shows
    }
    fn rectangle_2d(&mut self, _: [f32; 4], _: &WorldTransform2D, _: Vec2, _: [u8; 4]) {}
    fn rectangle_3d(&mut self, _: &WorldTransform3D, _: Vec2, _: [u8; 4]) {}
    fn segment_3d(&mut self, _: Vec3, _: Vec3, _: [u8; 4]) {}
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

fn guide(selected: bool) -> [u8; 4] {
    rgba_u8(ViewportPalette::from_theme().guide(selected))
}

struct Scene {
    world: World,
    nodes: HashMap<Entity, String>,
}

impl Scene {
    fn new() -> Self {
        let mut app = App::new();
        app.add_plugin(acacia_node::NodePlugin);
        register_lights(&mut app);
        app.world.register_component::<WorldTransform2D>("WorldTransform2D");
        Self {
            world: app.world,
            nodes: HashMap::new(),
        }
    }

    fn node(&mut self, id: &str, position: Vec2) -> Entity {
        let entity = self.world.spawn();
        self.world
            .add_component(entity, acacia_ecs::engine::world_transform_2d(position, 0.0, Vec2::ONE));
        self.nodes.insert(entity, id.to_owned());
        entity
    }

    fn point(&mut self, id: &str, position: Vec2, radius: f32) {
        let entity = self.node(id, position);
        self.world
            .add_component(entity, PointLight2D::default().with_radius(radius).unwrap());
    }

    fn spot(&mut self, id: &str, transform: WorldTransform2D, radius: f32, inner: f32, outer: f32) {
        let entity = self.world.spawn();
        self.world.add_component(entity, transform);
        self.nodes.insert(entity, id.to_owned());
        self.world.add_component(
            entity,
            SpotLight2D::default()
                .with_radius(radius)
                .and_then(|l| l.with_outer_angle(outer))
                .and_then(|l| l.with_inner_angle(inner))
                .unwrap(),
        );
    }

    fn directional(&mut self, id: &str, position: Vec2, direction: Vec2) {
        let entity = self.node(id, position);
        self.world.add_component(
            entity,
            DirectionalLight2D::default()
                .with_direction(direction.to_script())
                .unwrap(),
        );
    }

    /// The lines the guides draw with `selection` in `view_mode` while the
    /// light gizmos show or not.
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
        LightShapes2D.draw_guides(&context, &mut painter);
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

#[test]
fn a_point_light_draws_the_circle_its_radius_reaches() {
    let mut scene = Scene::new();
    let center = Vec2::new(3.0, -2.0);
    scene.point("lamp", center, 6.5);
    let lines = scene.draw(&[], ViewportViewMode::D2, true);
    assert_eq!(lines.len(), CIRCLE_SEGMENTS);
    assert_eq!(arcs(&lines, guide(false), center, 6.5), CIRCLE_SEGMENTS);
    assert!(lines.iter().all(|line| line.width == SCALE as f32), "one logical pixel");
}

#[test]
fn every_selected_light_takes_the_accent_and_the_rest_the_guide_color() {
    let mut scene = Scene::new();
    let centers = [Vec2::new(-20.0, 0.0), Vec2::ZERO, Vec2::new(20.0, 0.0)];
    for (id, center) in ["first", "active", "other"].into_iter().zip(centers) {
        scene.point(id, center, 2.0);
    }
    let lines = scene.draw(&["first", "active"], ViewportViewMode::D2, true);
    assert_eq!(arcs(&lines, guide(true), centers[0], 2.0), CIRCLE_SEGMENTS);
    assert_eq!(arcs(&lines, guide(true), centers[1], 2.0), CIRCLE_SEGMENTS);
    assert_eq!(arcs(&lines, guide(false), centers[2], 2.0), CIRCLE_SEGMENTS);
    assert_ne!(guide(true), guide(false));
}

#[test]
fn a_directional_light_draws_three_parallel_rays_the_way_it_shines() {
    let mut scene = Scene::new();
    let origin = Vec2::new(5.0, 5.0);
    scene.directional("sun", origin, Vec2::new(0.0, -3.0));
    let lines = scene.draw(&["sun"], ViewportViewMode::D2, true);
    assert_eq!(lines.len(), 3);
    let length = DIRECTIONAL_RAY_PX * SCALE as f32;
    let spacing = DIRECTIONAL_RAY_SPACING_PX * SCALE as f32;
    for line in &lines {
        assert_eq!(line.color, guide(true));
        assert!(close(line.to.x - line.from.x, 0.0) && close(line.to.y - line.from.y, -length));
    }
    let mut across: Vec<f32> = lines.iter().map(|line| line.from.x - origin.x).collect();
    across.sort_by(f32::total_cmp);
    assert!(close(across[0], -spacing) && close(across[1], 0.0) && close(across[2], spacing));
}

#[test]
fn hiding_the_lighting_gizmos_or_leaving_the_2d_view_hides_the_shapes() {
    let mut scene = Scene::new();
    scene.point("lamp", Vec2::ZERO, 4.0);
    scene.spot("spot", WorldTransform2D::identity(), 5.0, 0.3, 0.6);
    scene.directional("sun", Vec2::ZERO, Vec2::X);
    assert!(!scene.draw(&[], ViewportViewMode::D2, true).is_empty());
    assert!(scene.draw(&[], ViewportViewMode::D2, false).is_empty());
    assert!(scene.draw(&[], ViewportViewMode::D3, true).is_empty());
}

#[test]
fn a_spot_light_draws_its_outer_and_inner_cone_guides_along_rotation() {
    let mut scene = Scene::new();
    let origin = Vec2::new(4.0, -3.0);
    let rotation = std::f32::consts::FRAC_PI_2;
    let radius = 8.0;
    let inner = 0.25;
    let outer = 0.6;
    scene.spot(
        "beam",
        acacia_ecs::engine::world_transform_2d(origin, rotation, Vec2::new(-2.0, 1.0)),
        radius,
        inner,
        outer,
    );

    let lines = scene.draw(&["beam"], ViewportViewMode::D2, true);
    assert!(!lines.is_empty(), "SpotLight2D must draw its cone guide");
    assert!(lines.iter().all(|line| line.width == SCALE as f32), "one logical pixel");
    assert!(
        lines.iter().all(|line| line.color == guide(true)),
        "selected uses accent"
    );

    let has_ray = |angle: f32| {
        let tip = origin + Vec2::from_angle(angle) * radius;
        lines
            .iter()
            .any(|line| line.from.abs_diff_eq(origin, 1e-3) && line.to.abs_diff_eq(tip, 1e-3))
    };
    assert!(has_ray(rotation - outer), "missing outer -angle ray");
    assert!(has_ray(rotation + outer), "missing outer +angle ray");
    assert!(has_ray(rotation - inner), "missing inner -angle ray");
    assert!(has_ray(rotation + inner), "missing inner +angle ray");
    assert!(
        arcs(&lines, guide(true), origin, radius) >= 2,
        "SpotLight2D must draw arc segments along its radius"
    );

    // Full-circle outer_angle = PI draws a full circle without stray rays.
    let mut wide = Scene::new();
    wide.spot(
        "wide",
        acacia_ecs::engine::world_transform_2d(origin, 0.0, Vec2::ONE),
        radius,
        PI,
        PI,
    );
    let wide_lines = wide.draw(&[], ViewportViewMode::D2, true);
    assert_eq!(wide_lines.len(), CIRCLE_SEGMENTS);
    assert_eq!(arcs(&wide_lines, guide(false), origin, radius), CIRCLE_SEGMENTS);
}

#[test]
fn every_2d_light_is_marked_with_the_light_icon() {
    crate::initialize_editor_registry();
    let lights: Vec<&str> = acacia_editor_protocol::editor_registry()
        .entries::<GizmoIconComponent>()
        .iter()
        .filter(|icon| icon.kind == GizmoKind::Light)
        .map(|icon| icon.component)
        .collect();
    assert_eq!(
        lights,
        [
            "acacia.render2d.PointLight2D",
            "acacia.render2d.SpotLight2D",
            "acacia.render2d.DirectionalLight2D",
            "acacia.render2d.AmbientLight",
        ]
    );
}

/// A World View holding one 2D node with `component`, its id, and where its
/// icon sits on screen.
fn view_with(component: &str, fields: Table) -> (ViewportRenderer, String, [f32; 2]) {
    crate::initialize_editor_registry();
    let mut renderer = ViewportRenderer::new_without_gpu(320, 240);
    let id = Uuid::new_v4();
    let mut node = node_2d(id, [0.0, 0.0]);
    node.components.insert(component.to_owned(), Value::Table(fields));
    renderer.reload_world(&test_world(vec![node])).expect("the world loads");
    renderer.frame_origin();
    let [x, y] = renderer.screen_point([0.0, 0.0, 0.0]).expect("the node is in view");
    (renderer, id.to_string(), [x as f32, y as f32])
}

#[test]
fn a_loaded_2d_light_shows_an_icon_a_click_selects_until_the_lighting_gizmos_hide() {
    for component in ["PointLight2D", "SpotLight2D", "DirectionalLight2D", "AmbientLight"] {
        let (mut renderer, id, [x, y]) = view_with(component, Table::new());
        assert_eq!(renderer.pick_node_at(x, y), Some(id), "{component}'s icon picks it");
        renderer
            .world_mut()
            .expect("the view holds a world")
            .get_resource_mut::<GizmoConfig>()
            .expect("the World View draws gizmos")
            .set_group_enabled(GizmoGroup::LIGHTING, false);
        assert_eq!(
            renderer.pick_node_at(x, y),
            None,
            "hiding the lights hides {component}'s icon"
        );
    }
}

#[test]
fn a_loaded_point_light_keeps_its_authored_radius() {
    let mut fields = Table::new();
    fields.insert("Radius".to_owned(), Value::Float(7.5));
    let (renderer, id, _) = view_with("PointLight2D", fields);
    let entity = renderer.node_entity(&id).expect("the node loaded");
    let world = renderer.world().expect("the view holds a world");
    let light = world.get_component::<PointLight2D>(entity).expect("the light loaded");
    assert_eq!(light.radius(), 7.5);
    assert!(light.casts_shadows());
    assert_eq!(light.shadow_strength(), 1.0);
    assert_eq!(light.shadow_softness(), 0.0);
}

#[test]
fn a_loaded_point_light_keeps_its_authored_shadow_settings() {
    let mut fields = Table::new();
    fields.insert("CastsShadows".to_owned(), Value::Boolean(false));
    fields.insert("ShadowStrength".to_owned(), Value::Float(0.45));
    fields.insert("ShadowSoftness".to_owned(), Value::Float(0.7));
    let (renderer, id, _) = view_with("PointLight2D", fields);
    let entity = renderer.node_entity(&id).expect("the node loaded");
    let world = renderer.world().expect("the view holds a world");
    let light = world.get_component::<PointLight2D>(entity).expect("the light loaded");
    assert!(!light.casts_shadows());
    assert_eq!(light.shadow_strength(), 0.45);
    assert_eq!(light.shadow_softness(), 0.7);
}

#[test]
fn a_loaded_spot_light_keeps_its_authored_cone_and_shadow_settings() {
    let mut fields = Table::new();
    fields.insert("Radius".to_owned(), Value::Float(9.5));
    fields.insert("InnerAngle".to_owned(), Value::Float(0.25));
    fields.insert("OuterAngle".to_owned(), Value::Float(0.8));
    fields.insert("CastsShadows".to_owned(), Value::Boolean(false));
    fields.insert("ShadowStrength".to_owned(), Value::Float(0.55));
    fields.insert("ShadowSoftness".to_owned(), Value::Float(0.65));
    let (renderer, id, _) = view_with("SpotLight2D", fields);
    let entity = renderer.node_entity(&id).expect("the node loaded");
    let world = renderer.world().expect("the view holds a world");
    let light = world
        .get_component::<acacia_light2d::SpotLight2D>(entity)
        .expect("the spot light loaded");
    assert_eq!(light.radius(), 9.5);
    assert_eq!(light.inner_angle(), 0.25);
    assert_eq!(light.outer_angle(), 0.8);
    assert!(!light.casts_shadows());
    assert_eq!(light.shadow_strength(), 0.55);
    assert_eq!(light.shadow_softness(), 0.65);
}

/// Whether the light `component` has a cookie, and the cookie, once a World
/// View loads it from a node that authors `cookie` under `Cookie` or authors
/// no cookie.
fn loaded_cookie(component: &str, cookie: Option<Uuid>) -> (bool, impl PartialEq + std::fmt::Debug) {
    let mut fields = Table::new();
    if let Some(cookie) = cookie {
        fields.insert("Cookie".to_owned(), Value::String(cookie.to_string()));
    }
    let (renderer, id, _) = view_with(component, fields);
    let entity = renderer.node_entity(&id).expect("the node loaded");
    let world = renderer.world().expect("the view holds a world");
    let cookie = match component {
        "PointLight2D" => world.get_component::<PointLight2D>(entity).map(|light| light.cookie()),
        "SpotLight2D" => world.get_component::<SpotLight2D>(entity).map(|light| light.cookie()),
        other => panic!("{other} has no cookie"),
    }
    .expect("the light loaded");
    (!cookie.is_nil(), cookie)
}

#[test]
fn a_loaded_point_and_spot_light_keep_the_cookie_their_node_authors() {
    let lamp = Uuid::from_u128(0x0b6f_1a52_3c1d_4f7e_9a40_6d2e_8c5b_7a11);
    let window = Uuid::from_u128(0x5d13_2ac2_fbed_4858_9e09_f558_dcd1_c258);
    let point = loaded_cookie("PointLight2D", Some(lamp));
    let spot = loaded_cookie("SpotLight2D", Some(lamp));
    assert!(point.0 && spot.0, "both lights keep a cookie");
    assert_eq!(point, spot, "both lights name the texture the node authors");
    assert_ne!(point, loaded_cookie("PointLight2D", Some(window)));
    assert_ne!(spot, loaded_cookie("SpotLight2D", Some(window)));
    for component in ["PointLight2D", "SpotLight2D"] {
        assert!(!loaded_cookie(component, None).0, "{component} without the key");
    }
}

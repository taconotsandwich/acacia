use acacia_core::engine::EntityBits;
use acacia_core::engine::ToScript;
use acacia_core::{Entity, Vector3};
use acacia_ecs::{World, WorldTransform2D, WorldTransform3D};
use acacia_editor_host::world_view::extensions::WorldViewGuidePainter;
use acacia_editor_protocol::viewport::GizmoKind;
use acacia_editor_theme::viewport::{ViewportPalette, rgba_u8};
use acacia_light3d::{DirectionalLight3D, PointLight3D, SpotLight3D};
use acacia_render3d::Camera3D;
use glam::{Mat4, Quat, Vec2, Vec3};

use super::super::{GuideView, draw as draw_guides};
use super::{CIRCLE_SEGMENTS, DIRECTIONAL_DISC_RADIUS, DIRECTIONAL_RAYS, MAX_SPOT_ANGLE, MIN_RANGE, handles};

const EPSILON: f32 = 1.0e-3;

/// The segments the guides draw, with their colors, and the gizmo kinds the
/// painter hides.
#[derive(Default)]
struct Recorder {
    hidden: Vec<GizmoKind>,
    segments: Vec<(Vec3, Vec3, [u8; 4])>,
}

impl WorldViewGuidePainter for Recorder {
    fn shows(&self, kind: GizmoKind) -> bool {
        !self.hidden.contains(&kind)
    }

    fn rectangle_2d(&mut self, _: [f32; 4], _: &WorldTransform2D, _: Vec2, _: [u8; 4]) {}

    fn rectangle_3d(&mut self, _: &WorldTransform3D, _: Vec2, _: [u8; 4]) {}

    fn segment_3d(&mut self, from: Vec3, to: Vec3, color: [u8; 4]) {
        self.segments.push((from, to, color));
    }

    fn screen_rectangle(&mut self, _: [u32; 4], _: [u8; 4]) {}

    fn screen_line(&mut self, _: [f32; 2], _: [f32; 2], _: f32, _: [u8; 4]) {}

    fn screen_disc(&mut self, _: [f32; 2], _: f32, _: [u8; 4]) {}

    fn screen_ring(&mut self, _: [f32; 2], _: f32, _: f32, _: [u8; 4]) {}
}

/// A view from `eye` toward the origin, with +Y up.
fn view_from(eye: Vec3) -> Mat4 {
    glam::camera::rh::proj::directx::perspective(1.0, 1.0, 0.1, 500.0)
        * glam::camera::rh::view::look_at_mat4(eye, Vec3::ZERO, Vec3::Y)
}

/// A world that holds transforms, lights and cameras.
fn world() -> World {
    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<PointLight3D>("PointLight3D");
    world.register_component::<SpotLight3D>("SpotLight3D");
    world.register_component::<DirectionalLight3D>("DirectionalLight3D");
    world.register_component::<Camera3D>("Camera3D");
    world
}

fn placed(world: &mut World, position: Vec3, rotation: Quat) -> Entity {
    let entity = world.spawn();
    world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(position.to_script())
            .with_local_rotation(rotation.to_script())
            .with_local_scale(Vector3::ONE)
            .to_world(),
    );
    entity
}

/// The segments the guides draw for `world`, seen from `eye`, with the
/// entities of `selection` selected and the `hidden` kinds hidden.
fn guides(world: &World, eye: Vec3, selection: &[Entity], hidden: Vec<GizmoKind>) -> Vec<(Vec3, Vec3, [u8; 4])> {
    let palette = ViewportPalette::from_theme();
    let mut recorder = Recorder {
        hidden,
        segments: Vec::new(),
    };
    let editor_camera = Entity::new(u32::MAX - 1, 0);
    draw_guides(
        &GuideView {
            world,
            editor_camera,
            selection,
            view_proj: view_from(eye),
            palette: &palette,
        },
        &mut recorder,
    );
    recorder.segments
}

fn guide(selected: bool) -> [u8; 4] {
    rgba_u8(ViewportPalette::from_theme().guide(selected))
}

#[test]
fn a_point_light_draws_its_range_sphere_and_the_circle_facing_the_view() {
    let mut world = world();
    let center = Vec3::new(1.0, 2.0, 3.0);
    let light = placed(&mut world, center, Quat::from_rotation_y(0.4));
    world.add_component(light, PointLight3D::default().with_range(4.0).unwrap());
    let eye = Vec3::new(1.0, 2.0, 30.0);
    let segments = guides(&world, eye, &[light], Vec::new());

    assert_eq!(
        segments.len(),
        4 * CIRCLE_SEGMENTS,
        "three great circles and one facing the view"
    );
    for &(from, to, color) in &segments {
        assert!((from.distance(center) - 4.0).abs() < EPSILON, "{from:?}");
        assert!((to.distance(center) - 4.0).abs() < EPSILON, "{to:?}");
        assert_eq!(color, guide(true), "the selected light takes the accent");
    }
    // The facing circle lies in the plane through the centre square to the
    // way the view looks.
    let looking = (Vec3::ZERO - eye).normalize();
    let facing = &segments[3 * CIRCLE_SEGMENTS..];
    assert!(
        facing
            .iter()
            .all(|(from, _, _)| (*from - center).dot(looking).abs() < EPSILON)
    );
}

#[test]
fn every_selected_light_takes_the_accent_and_the_rest_the_guide_color() {
    let mut world = world();
    let lamp = |world: &mut World, x: f32| {
        let light = placed(world, Vec3::new(x, 0.0, 0.0), Quat::IDENTITY);
        world.add_component(light, PointLight3D::default().with_range(1.0).unwrap());
        light
    };
    let first = lamp(&mut world, -4.0);
    let second = lamp(&mut world, 0.0);
    let unselected = lamp(&mut world, 4.0);
    let segments = guides(&world, Vec3::new(0.0, 0.0, 30.0), &[first, second], Vec::new());

    assert_eq!(segments.len(), 3 * 4 * CIRCLE_SEGMENTS);
    for (center, light) in [(-4.0, first), (0.0, second), (4.0, unselected)] {
        let colors: std::collections::HashSet<[u8; 4]> = segments
            .iter()
            .filter(|(from, _, _)| (from.distance(Vec3::new(center, 0.0, 0.0)) - 1.0).abs() < EPSILON)
            .map(|(_, _, color)| *color)
            .collect();
        let selected = light != unselected;
        assert_eq!(
            colors,
            [guide(selected)].into(),
            "the light at x = {center} is drawn as selected: {selected}"
        );
    }
}

#[test]
fn a_spot_light_draws_its_cone_to_the_outer_circle_and_a_dim_dashed_inner_circle() {
    let mut world = world();
    let position = Vec3::new(0.0, 1.0, 0.0);
    let light = placed(&mut world, position, Quat::IDENTITY);
    world.add_component(
        light,
        SpotLight3D::default()
            .with_range(5.0)
            .unwrap()
            .with_inner_angle(0.2)
            .unwrap()
            .with_outer_angle(0.5)
            .unwrap(),
    );
    let segments = guides(&world, Vec3::new(20.0, 10.0, 20.0), &[], Vec::new());
    let (outer, inner): (Vec<_>, Vec<_>) = segments.iter().partition(|(_, _, color)| *color == guide(false));
    assert_eq!(outer.len(), CIRCLE_SEGMENTS + 4, "the outer circle and four side lines");
    assert_eq!(
        inner.len(),
        CIRCLE_SEGMENTS / 2,
        "every other segment of the inner circle"
    );

    let tip = position + Vec3::Z * 5.0;
    let outer_radius = 5.0 * 0.5_f32.tan();
    let inner_radius = 5.0 * 0.2_f32.tan();
    let (circle, sides) = outer.split_at(CIRCLE_SEGMENTS);
    assert!(
        circle
            .iter()
            .all(|(from, _, _)| (from.distance(tip) - outer_radius).abs() < EPSILON)
    );
    assert!(circle.iter().all(|(from, _, _)| (from.z - tip.z).abs() < EPSILON));
    for (from, to, _) in sides {
        assert_eq!(*from, position, "a side line runs from the light");
        assert!((to.distance(tip) - outer_radius).abs() < EPSILON, "to the rim: {to:?}");
    }
    for (from, to, color) in &inner {
        assert!((from.distance(tip) - inner_radius).abs() < EPSILON);
        assert!((to.distance(tip) - inner_radius).abs() < EPSILON);
        assert_eq!(color[3], (0.45_f32 * 255.0).round() as u8);
    }
}

#[test]
fn a_directional_light_draws_a_disc_facing_its_light_with_parallel_rays() {
    let mut world = world();
    let rotation = Quat::from_rotation_x(-0.7);
    let light = placed(&mut world, Vec3::ZERO, rotation);
    world.add_component(light, DirectionalLight3D::default());
    let segments = guides(&world, Vec3::new(10.0, 10.0, 10.0), &[], Vec::new());
    assert_eq!(segments.len(), CIRCLE_SEGMENTS + DIRECTIONAL_RAYS);

    let forward = rotation * Vec3::Z;
    let (disc, rays) = segments.split_at(CIRCLE_SEGMENTS);
    for (from, _, _) in disc {
        assert!((from.length() - DIRECTIONAL_DISC_RADIUS).abs() < EPSILON);
        assert!(
            from.dot(forward).abs() < EPSILON,
            "the disc faces where the light shines"
        );
    }
    for (from, to, _) in rays {
        assert!(
            (from.length() - DIRECTIONAL_DISC_RADIUS).abs() < EPSILON,
            "a ray starts on the rim"
        );
        assert!(
            (*to - *from).abs_diff_eq(forward, EPSILON),
            "a 1 m ray the way the light shines"
        );
    }
}

#[test]
fn hiding_a_gizmo_kind_hides_its_guides() {
    let mut world = world();
    let light = placed(&mut world, Vec3::ZERO, Quat::IDENTITY);
    world.add_component(light, DirectionalLight3D::default());
    let camera = placed(&mut world, Vec3::new(0.0, 0.0, 5.0), Quat::IDENTITY);
    world.add_component(camera, Camera3D::default());
    let eye = Vec3::new(10.0, 10.0, 10.0);

    let all = guides(&world, eye, &[], Vec::new()).len();
    let lights = CIRCLE_SEGMENTS + DIRECTIONAL_RAYS;
    let frustum = acacia_render::WIRE_BOX_EDGES.len();
    assert_eq!(all, lights + frustum);
    assert_eq!(guides(&world, eye, &[], vec![GizmoKind::Light]).len(), frustum);
    assert_eq!(guides(&world, eye, &[], vec![GizmoKind::Camera]).len(), lights);
    assert_eq!(guides(&world, eye, &[], vec![GizmoKind::Audio]).len(), all);
}

#[test]
fn a_point_light_handle_drags_the_range_on_the_circle_facing_the_view() {
    let mut world = world();
    let center = Vec3::new(0.0, 0.0, -2.0);
    let light = placed(&mut world, center, Quat::IDENTITY);
    world.add_component(light, PointLight3D::default().with_range(3.0).unwrap());
    let found = handles(&world, light, view_from(Vec3::new(0.0, 0.0, 20.0)));
    assert_eq!(found.len(), 4);
    let mut sides: Vec<Vec3> = found.iter().map(|handle| (handle.at - center) / 3.0).collect();
    sides.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let expected = [Vec3::NEG_X, Vec3::NEG_Y, Vec3::Y, Vec3::X];
    for (side, expected) in sides.iter().zip(expected) {
        assert!(side.abs_diff_eq(expected, EPSILON), "{side:?} is not {expected:?}");
    }
    for handle in &found {
        assert_eq!(
            (handle.component, handle.field, handle.value),
            ("PointLight3D", "range", 3.0)
        );
        assert_eq!(handle.min, MIN_RANGE);
        // A ray straight down the view through (5, 0) sits 5 from the centre.
        let value = handle.value_along(Vec3::new(5.0, 0.0, 20.0), Vec3::NEG_Z);
        assert!(value.is_some_and(|value| (value - 5.0).abs() < EPSILON), "{value:?}");
    }

    (found[0].write)(&mut world, light, 7.0);
    assert_eq!(world.get_component::<PointLight3D>(light).unwrap().range(), 7.0);
}

#[test]
fn spot_light_handles_drag_the_range_at_the_tip_and_the_outer_angle_on_the_rim() {
    let mut world = world();
    let light = placed(&mut world, Vec3::ZERO, Quat::IDENTITY);
    world.add_component(
        light,
        SpotLight3D::default()
            .with_range(4.0)
            .unwrap()
            .with_inner_angle(0.25)
            .unwrap()
            .with_outer_angle(0.5)
            .unwrap(),
    );
    let found = handles(&world, light, view_from(Vec3::new(20.0, 0.0, 2.0)));
    let [range, outer] = found.as_slice() else {
        panic!(
            "a spot light has a range and an outer angle handle, got {}",
            found.len()
        );
    };

    assert_eq!(
        (range.component, range.field, range.value),
        ("SpotLight3D", "range", 4.0)
    );
    assert!(
        range.at.abs_diff_eq(Vec3::Z * 4.0, EPSILON),
        "at the tip: {:?}",
        range.at
    );
    let value = range.value_along(Vec3::new(5.0, 0.0, 6.0), Vec3::NEG_X);
    assert!(value.is_some_and(|value| (value - 6.0).abs() < EPSILON), "{value:?}");

    assert_eq!(
        (outer.component, outer.field, outer.value),
        ("SpotLight3D", "outer_angle", 0.5)
    );
    let rim = Vec3::new(0.0, 4.0 * 0.5_f32.tan(), 4.0);
    assert!(outer.at.abs_diff_eq(rim, EPSILON), "on the rim: {:?}", outer.at);
    // A ray through (y, z) = (1, 1) opens the cone to 45 degrees; one along
    // the axis closes it no further than the inner angle, and one behind
    // the light opens it no wider than the widest cone.
    let value = outer.value_along(Vec3::new(5.0, 1.0, 1.0), Vec3::NEG_X);
    assert!(value.is_some_and(|value| (value - std::f32::consts::FRAC_PI_4).abs() < EPSILON));
    assert_eq!(outer.value_along(Vec3::new(5.0, 0.0, 3.0), Vec3::NEG_X), Some(0.25));
    assert_eq!(
        outer.value_along(Vec3::new(5.0, 1.0, -1.0), Vec3::NEG_X),
        Some(MAX_SPOT_ANGLE)
    );

    (range.write)(&mut world, light, 9.0);
    (outer.write)(&mut world, light, 0.75);
    let light = world.get_component::<SpotLight3D>(light).unwrap();
    assert_eq!((light.range(), light.outer_angle()), (9.0, 0.75));
}

#[test]
fn only_point_and_spot_lights_have_handles() {
    let mut world = world();
    let sun = placed(&mut world, Vec3::ZERO, Quat::IDENTITY);
    world.add_component(sun, DirectionalLight3D::default());
    let bare = world.spawn();
    world.add_component(bare, PointLight3D::default());
    let view = view_from(Vec3::new(0.0, 0.0, 10.0));
    assert!(handles(&world, sun, view).is_empty());
    assert!(
        handles(&world, bare, view).is_empty(),
        "a light without a transform has no handles"
    );
}

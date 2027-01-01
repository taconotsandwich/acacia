//! Lights, cameras and audio sources show as screen-space icons the pointer
//! can click, and the active light shows handles that drag its range.

use acacia_core::engine::ToScript;
use std::collections::HashSet;

use acacia_core::Rect;
use acacia_editor::session::EditorSession;
use acacia_editor::state::NodeDimension;
use acacia_editor_host::render_coordinator::{RenderCoordinator, VisibleRenderers};
use acacia_editor_host::viewport_input::{BoxSelectMode, ViewportInput, ViewportPointer};
use acacia_editor_host::world_view::WorldView;
use acacia_editor_host::world_view::light_handles::LightEdit;
use acacia_editor_protocol::viewport::GizmoKind;
use acacia_editor_theme::Rgba8;
use acacia_editor_theme::viewport::{ViewportPalette, rgba_u8};
use acacia_gizmos::{GizmoConfig, GizmoGroup};
use acacia_node::NodeComponentRegistry;
use glam::Vec2;

use super::*;
use crate::viewport::gizmo_icons::ICON_PX;
use crate::viewport::light_handles::LIGHT_HANDLE_PX;

const WIDTH: u32 = 400;
const HEIGHT: u32 = 300;

/// A 3D view looking down -Z at the origin, whose world knows the point
/// light's component and descriptor.
fn view() -> ViewportRenderer {
    let mut renderer = ViewportRenderer::new_without_gpu(WIDTH, HEIGHT);
    install_test_view_3d(&mut renderer, None, 0);
    renderer.app.world.register_component::<PointLight3D>("PointLight3D");
    renderer.editor_camera.frame(Vec3::ZERO, 5.0);
    renderer.editor_camera.set_angles(std::f32::consts::PI, 0.0);
    let mut registry = renderer
        .app
        .world
        .get_resource_mut::<NodeComponentRegistry>()
        .expect("the World View loads nodes");
    if registry.get_by_name("PointLight3D").is_none() {
        acacia_light3d::register_point_light_descriptor(&mut registry);
    }
    renderer
}

/// A point light node `id` at `position` with `range`.
fn lamp(renderer: &mut ViewportRenderer, id: &str, position: Vec3, range: f32) -> Entity {
    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(entity, at(position));
    renderer
        .app
        .world
        .add_component(entity, PointLight3D::default().with_range(range).unwrap());
    renderer.entity_to_node.insert(entity, id.to_owned());
    entity
}

fn screen(renderer: &ViewportRenderer, position: Vec3) -> Vec2 {
    renderer.screen_position(position).expect("in front of the view")
}

fn gizmo_settings(renderer: &mut ViewportRenderer) -> acacia_ecs::MutRef<'_, GizmoConfig> {
    renderer
        .app
        .world
        .get_resource_mut::<GizmoConfig>()
        .expect("the World View draws gizmos")
}

/// The colors `draw` paints over an empty frame.
fn painted(draw: impl FnOnce(&mut OverlayMarks)) -> HashSet<[u8; 4]> {
    let mut marks = OverlayMarks::new(WIDTH, HEIGHT);
    draw(&mut marks);
    let mut frame = vec![0; (WIDTH * HEIGHT * 4) as usize];
    marks.paint(&mut frame, None);
    frame
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| **pixel != [0; 4])
        .copied()
        .collect()
}

/// The pixel a line of `color` paints over an empty frame.
fn line_of(color: Rgba8) -> HashSet<[u8; 4]> {
    painted(|marks| marks.line((0, 0), (8, 0), rgba_u8(color)))
}

#[test]
fn a_light_shows_an_icon_that_a_click_selects_it_by() {
    let mut renderer = view();
    lamp(&mut renderer, "lamp", Vec3::ZERO, 2.0);
    let centre = screen(&renderer, Vec3::ZERO);

    let icons = renderer.screen_icons();
    assert_eq!(icons.len(), 1);
    assert_eq!(icons[0].kind, GizmoKind::Light);
    assert!(icons[0].centre.abs_diff_eq(centre, 1e-3));

    let edge = ICON_PX * 0.5;
    let inside = edge - 0.5;
    assert_eq!(
        renderer.pick_node_at(centre.x + inside, centre.y - inside).as_deref(),
        Some("lamp")
    );
    assert_eq!(
        renderer.pick_node_at(centre.x + edge + 1.0, centre.y).as_deref(),
        None,
        "a light has no mesh to pick beside its icon"
    );
}

/// A left click on a light's icon goes the way every World View click goes,
/// from the viewport input through the render coordinator's pick, and
/// selects the light; a click beside the icon meets nothing and selects
/// nothing.
#[test]
fn a_click_on_a_light_icon_selects_the_light_through_the_viewport_input() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::new();
    assert!(session.new_world(None).is_success());
    let (result, node) = session.create_node_with_preset("Lamp", &[], NodeDimension::D3);
    assert!(result.is_success(), "{}", result.message);
    let node = node.expect("a node");
    assert!(session.select_nodes(&[]).is_success());

    let mut renderer = view();
    lamp(&mut renderer, &node, Vec3::ZERO, 2.0);
    let centre = screen(&renderer, Vec3::ZERO);
    let render = RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(renderer),
            asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
        }),
        0,
    );
    let mut input = ViewportInput::default();
    let mut click = |session: &mut EditorSession, at: Vec2| {
        for pressed in [true, false] {
            let pointer = ViewportPointer {
                button: "left",
                pressed,
                cancelled: false,
                alt: false,
                additive: false,
                box_select: BoxSelectMode::Replace,
                position: at.to_array(),
                buffer_position: at.to_array(),
            };
            if let Some(result) = input.pointer_event(session, &render, pointer) {
                assert!(result.is_success(), "{}", result.message);
            }
        }
        assert_eq!(input.drag_mode(), None, "a click leaves no drag behind");
        session.snapshot().selected_node_ids
    };

    let edge = ICON_PX * 0.5;
    assert!(click(&mut session, centre + Vec2::new(edge + 1.0, 0.0)).is_empty());
    let inside = edge - 0.5;
    assert_eq!(
        click(&mut session, centre + Vec2::new(inside, -inside)),
        std::slice::from_ref(&node)
    );
    assert_eq!(session.snapshot().selected_node_id, node);
}

#[test]
fn an_icon_takes_text_2_text_under_the_pointer_and_the_accent_when_selected() {
    let palette = ViewportPalette::from_theme();
    let mut renderer = view();
    lamp(&mut renderer, "lamp", Vec3::ZERO, 2.0);
    let centre = screen(&renderer, Vec3::ZERO);
    let icons = |renderer: &ViewportRenderer| painted(|marks| renderer.draw_gizmo_icons(marks));

    assert_eq!(icons(&renderer), line_of(palette.text_2));
    renderer.hover_gizmo(f64::from(centre.x), f64::from(centre.y));
    assert_eq!(icons(&renderer), line_of(palette.text));
    renderer.set_selection(&["lamp".to_owned()]);
    assert_eq!(icons(&renderer), line_of(palette.accent));
}

#[test]
fn hiding_the_lighting_gizmos_or_every_gizmo_hides_light_icons() {
    let mut renderer = view();
    lamp(&mut renderer, "lamp", Vec3::ZERO, 2.0);
    let centre = screen(&renderer, Vec3::ZERO);

    gizmo_settings(&mut renderer).set_group_enabled(GizmoGroup::CAMERAS, false);
    gizmo_settings(&mut renderer).set_group_enabled(GizmoGroup::AUDIO, false);
    assert_eq!(renderer.screen_icons().len(), 1, "other groups leave lights shown");

    gizmo_settings(&mut renderer).set_group_enabled(GizmoGroup::LIGHTING, false);
    assert!(renderer.screen_icons().is_empty());
    assert_eq!(renderer.pick_node_at(centre.x, centre.y), None);

    gizmo_settings(&mut renderer).set_group_enabled(GizmoGroup::LIGHTING, true);
    gizmo_settings(&mut renderer).set_enabled(false);
    assert!(renderer.screen_icons().is_empty());
}

#[test]
fn inactive_unloaded_and_unmarked_nodes_show_no_icon() {
    let mut renderer = view();
    let hidden = lamp(&mut renderer, "hidden", Vec3::ZERO, 2.0);
    renderer.app.world.set_active(hidden, false);
    let unloaded = lamp(&mut renderer, "unloaded", Vec3::X, 2.0);
    renderer.entity_to_node.remove(&unloaded);
    let plain = renderer.app.world.spawn();
    renderer.app.world.add_component(plain, at(Vec3::Y));
    renderer.entity_to_node.insert(plain, "plain".to_owned());
    assert!(renderer.screen_icons().is_empty());
}

#[test]
fn a_box_meets_a_light_by_its_icon_while_its_group_shows() {
    let mut renderer = view();
    lamp(&mut renderer, "lamp", Vec3::ZERO, 2.0);
    let centre = screen(&renderer, Vec3::ZERO);
    let half = ICON_PX * 0.5;
    let beside = |gap: f32| {
        let min = Vec2::new(centre.x + half + gap, centre.y - 2.0);
        Rect::from_min_max(min.to_script(), (min + Vec2::splat(4.0)).to_script())
    };
    assert_eq!(
        renderer.nodes_in_rect(beside(-1.0)),
        ["lamp"],
        "a box over the icon's edge meets the light"
    );
    assert!(
        renderer.nodes_in_rect(beside(1.0)).is_empty(),
        "a box just past the icon misses the light, which has no bounds"
    );
    gizmo_settings(&mut renderer).set_group_enabled(GizmoGroup::LIGHTING, false);
    assert!(
        renderer.nodes_in_rect(beside(-1.0)).is_empty(),
        "a hidden icon is not met"
    );
}

#[test]
fn the_icons_follow_entity_order_and_the_nearest_takes_the_click() {
    let mut renderer = view();
    let first = lamp(&mut renderer, "first", Vec3::ZERO, 2.0);
    let second = lamp(&mut renderer, "second", Vec3::new(0.05, 0.0, 0.0), 2.0);
    let order: Vec<Entity> = renderer.screen_icons().iter().map(|icon| icon.entity).collect();
    assert_eq!(order, [first, second]);
    let near_second = screen(&renderer, Vec3::new(0.06, 0.0, 0.0));
    assert_eq!(
        renderer.pick_node_at(near_second.x, near_second.y).as_deref(),
        Some("second")
    );
}

#[test]
fn a_light_handle_drags_the_active_light_and_escape_puts_it_back() {
    let mut renderer = view();
    let light = lamp(&mut renderer, "lamp", Vec3::ZERO, 2.0);
    let range = |renderer: &ViewportRenderer| renderer.app.world.get_component::<PointLight3D>(light).unwrap().range();
    let handle = screen(&renderer, Vec3::X * 2.0);
    let (x, y) = (f64::from(handle.x), f64::from(handle.y));

    assert_eq!(
        WorldView::begin_light_drag(&mut renderer, x, y),
        None,
        "an unselected light has no handles"
    );
    renderer.set_selection(&["lamp".to_owned()]);
    assert_eq!(
        WorldView::begin_light_drag(&mut renderer, x, y),
        Some(LightEdit {
            node: "lamp".to_owned(),
            component: "PointLight3D",
            field: "range",
            value: 2.0,
        })
    );
    let to = screen(&renderer, Vec3::X * 3.5);
    let edit = WorldView::light_drag_to(&mut renderer, f64::from(to.x), f64::from(to.y)).expect("a drag");
    assert!((edit.value - 3.5).abs() < 1e-3, "{edit:?}");
    assert_eq!(range(&renderer), edit.value, "the drag previews in the shown world");
    assert_eq!(WorldView::end_light_drag(&mut renderer, true), Some(edit.clone()));
    assert_eq!(range(&renderer), edit.value);
    assert_eq!(
        WorldView::light_drag_to(&mut renderer, x, y),
        None,
        "the handle was let go"
    );

    let handle = screen(&renderer, Vec3::X * edit.value);
    let (x, y) = (f64::from(handle.x), f64::from(handle.y));
    assert!(WorldView::begin_light_drag(&mut renderer, x, y).is_some());
    let far = screen(&renderer, Vec3::X * 80.0);
    let clamped = WorldView::light_drag_to(&mut renderer, f64::from(far.x), f64::from(far.y)).unwrap();
    assert_eq!(clamped.value, 50.0, "a handle keeps the value inside its bounds");
    let restored = WorldView::end_light_drag(&mut renderer, false).unwrap();
    assert_eq!(restored.value, edit.value);
    assert_eq!(
        range(&renderer),
        edit.value,
        "letting go without keeping puts the field back"
    );
    assert_eq!(WorldView::end_light_drag(&mut renderer, true), None);
}

#[test]
fn light_handles_show_as_accent_squares_only_for_the_active_light_in_3d() {
    let palette = ViewportPalette::from_theme();
    let mut renderer = view();
    lamp(&mut renderer, "lamp", Vec3::ZERO, 2.0);
    let handles = |renderer: &ViewportRenderer| painted(|marks| renderer.draw_light_handles(marks));
    assert!(handles(&renderer).is_empty());

    renderer.set_selection(&["lamp".to_owned()]);
    let accent = rgba_u8(palette.accent);
    assert_eq!(handles(&renderer), HashSet::from([accent]));
    let centre = screen(&renderer, Vec3::X * 2.0);
    let half = LIGHT_HANDLE_PX * 0.5;
    let grab = |renderer: &mut ViewportRenderer, dx: f32| {
        let grabbed = renderer.begin_light_drag(f64::from(centre.x + dx), f64::from(centre.y));
        renderer.end_light_drag(false);
        grabbed.is_some()
    };
    assert!(grab(&mut renderer, half - 0.5), "the square's edge grabs the handle");
    assert!(!grab(&mut renderer, half + 1.0), "outside the square grabs nothing");

    gizmo_settings(&mut renderer).set_group_enabled(GizmoGroup::LIGHTING, false);
    assert!(handles(&renderer).is_empty(), "hidden lights have no handles");
    assert!(!grab(&mut renderer, 0.0));
}

#[test]
fn the_guides_see_every_selected_light_and_only_the_active_light_shows_handles() {
    let mut renderer = view();
    let guided = install_test_view_3d(&mut renderer, None, 0);
    let first = lamp(&mut renderer, "first", Vec3::new(-1.0, 0.0, 0.0), 0.5);
    let active = lamp(&mut renderer, "active", Vec3::new(1.0, 0.0, 0.0), 0.5);
    lamp(&mut renderer, "other", Vec3::new(0.0, 1.0, 0.0), 0.5);
    renderer.set_selection(&["first".to_owned(), "active".to_owned()]);

    renderer.draw_authoring_guides(&mut OverlayMarks::new(WIDTH, HEIGHT));
    assert_eq!(
        *guided.borrow(),
        [first, active],
        "the 3D guides take the whole selection, the active node last"
    );

    let handles: Vec<Vec2> = renderer.light_handles().into_iter().map(|(_, centre)| centre).collect();
    assert_eq!(
        handles,
        [screen(&renderer, Vec3::new(1.5, 0.0, 0.0))],
        "only the active light has handles"
    );
    let first_handle = screen(&renderer, Vec3::new(-0.5, 0.0, 0.0));
    assert_eq!(
        renderer.begin_light_drag(f64::from(first_handle.x), f64::from(first_handle.y)),
        None,
        "a light selected but not active has no handle to grab"
    );
}

#[test]
fn light_icon_arc_sweeps_over_the_left_bulb_and_leaves_bottom_neck_open() {
    let mut renderer = view();
    renderer.resize_display(WIDTH, HEIGHT, 4.0);
    lamp(&mut renderer, "lamp", Vec3::ZERO, 2.0);
    let centre = screen(&renderer, Vec3::ZERO);
    let mut marks = OverlayMarks::new(WIDTH, HEIGHT);
    renderer.draw_gizmo_icons(&mut marks);
    let mut frame = vec![0_u8; (WIDTH * HEIGHT * 4) as usize];
    marks.paint(&mut frame, None);
    let pixel = |x: i32, y: i32| {
        let idx = ((y as usize) * WIDTH as usize + (x as usize)) * 4;
        [frame[idx], frame[idx + 1], frame[idx + 2], frame[idx + 3]]
    };

    let half = renderer.icon_half_px();
    let cx = centre.x.round() as i32;
    let gap_y = (centre.y + 0.2 * half).round() as i32;
    assert_eq!(pixel(cx, gap_y), [0, 0, 0, 0], "bulb neck opening stays unpainted");

    let left_x = (centre.x - 0.433 * half).round() as i32;
    let left_y = (centre.y - 0.05 * half).round() as i32;
    let has_left_arc =
        ((left_y - 1)..=(left_y + 1)).any(|y| ((left_x - 1)..=(left_x + 1)).any(|x| pixel(x, y) != [0, 0, 0, 0]));
    assert!(has_left_arc, "expected bulb arc near ({left_x}, {left_y})");
}

#[test]
fn light_handle_square_stays_centered_within_handle_bounds() {
    let palette = ViewportPalette::from_theme();
    let accent = rgba_u8(palette.accent);
    let mut renderer = view();
    lamp(&mut renderer, "lamp", Vec3::ZERO, 2.0);
    renderer.set_selection(&["lamp".to_owned()]);
    let centre = screen(&renderer, Vec3::X * 2.0);
    let half = LIGHT_HANDLE_PX * 0.5;

    let mut marks = OverlayMarks::new(WIDTH, HEIGHT);
    renderer.draw_light_handles(&mut marks);
    let mut frame = vec![0_u8; (WIDTH * HEIGHT * 4) as usize];
    marks.paint(&mut frame, None);
    let min_x = (centre.x - half).floor() as i32 - 1;
    let max_x = (centre.x + half).ceil() as i32 + 1;
    let min_y = (centre.y - half).floor() as i32 - 1;
    let max_y = (centre.y + half).ceil() as i32 + 1;

    for (index, pixel) in frame.as_chunks::<4>().0.iter().enumerate() {
        if *pixel == [0; 4] {
            continue;
        }
        let x = (index % WIDTH as usize) as i32;
        let y = (index / WIDTH as usize) as i32;
        assert!(
            (min_x..=max_x).contains(&x) && (min_y..=max_y).contains(&y),
            "handle pixel ({x}, {y}) escaped bounds around {centre:?}"
        );
    }
    let bottom_left = ((centre.y as usize + 2) * WIDTH as usize + (centre.x as usize - 2)) * 4;
    assert_eq!(&frame[bottom_left..bottom_left + 4], &accent);
}

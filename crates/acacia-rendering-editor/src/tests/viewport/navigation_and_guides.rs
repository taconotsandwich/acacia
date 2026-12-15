use super::*;

#[test]
fn a_screen_rect_marks_the_requested_edges() {
    let width = 8;
    let height = 8;
    let mut frame = vec![0_u8; width * height * 4];
    for pixel in frame.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }

    let mut marks = OverlayMarks::new(width as u32, height as u32);
    marks.screen_rect([1, 2, 4, 3], [255, 0, 0, 255]);
    marks.paint(&mut frame, None);

    let top_left = (2 * width + 1) * 4;
    let bottom_right = (5 * width + 5) * 4;
    assert_eq!(frame[top_left], 255);
    assert_eq!(frame[bottom_right], 255);
}

/// Pixels the authoring guides paint over the black base frame for one
/// light at the origin.
pub fn light_guide_pixels(add_light: impl FnOnce(&mut ViewportRenderer, acacia_core::Entity)) -> usize {
    let mut r = ViewportRenderer::new(64, 64);
    let entity = r.app.world.spawn();
    r.app.world.add_component(entity, at(Vec3::ZERO));
    add_light(&mut r, entity);
    r.presentable_frame()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] != 0 || px[1] != 0 || px[2] != 0)
        .count()
}

#[test]
fn canvas2d_rect_paints_all_four_corners_with_non_zero_view_min() {
    let renderer = ViewportRenderer::new_without_gpu(32, 32);
    let mut marks = OverlayMarks::new(32, 32);
    let view_rect = acacia_core::Aabb2D::new(Vec2::new(2.0, 2.0), Vec2::new(10.0, 10.0));
    let transform = acacia_ecs::GlobalTransform2D {
        position: Vec2::new(6.0, 6.0),
        rotation: 0.0,
        scale: Vec2::ONE,
    };
    renderer.draw_canvas2d_rect(&mut marks, view_rect, &transform, [4.0, 4.0], [255, 0, 0, 255]);
    let mut pixels = vec![0_u8; 32 * 32 * 4];
    marks.paint(&mut pixels, None);
    let red_at = |x: usize, y: usize| pixels[(y * 32 + x) * 4] == 255;
    // Corners map to x in {8, 24} and y in {8, 24}.
    assert!(red_at(8, 8) && red_at(24, 8) && red_at(24, 24) && red_at(8, 24));
    assert!(!renderer.export_trace().is_empty());
    assert!(renderer.screen_guide_rectangles().is_empty());
}

#[test]
fn canvas2d_rect_rotates_corners_using_cosine_on_y() {
    let renderer = ViewportRenderer::new_without_gpu(64, 64);
    let mut marks = OverlayMarks::new(64, 64);
    let view_rect = acacia_core::Aabb2D::new(Vec2::splat(-8.0), Vec2::splat(8.0));
    let transform = acacia_ecs::GlobalTransform2D {
        position: Vec2::ZERO,
        rotation: std::f32::consts::FRAC_PI_3,
        scale: Vec2::ONE,
    };
    renderer.draw_canvas2d_rect(&mut marks, view_rect, &transform, [4.0, 4.0], [255, 0, 0, 255]);
    let mut pixels = vec![0_u8; 64 * 64 * 4];
    marks.paint(&mut pixels, None);
    let red_at = |x: usize, y: usize| pixels[(y * 64 + x) * 4] == 255;
    assert!(red_at(29, 21), "rotated top-right corner should map near (29, 21)");
    assert!(
        !(0..64).any(|x| red_at(x, 9)),
        "rotated rectangle should not stretch into row 9"
    );
}

#[test]
fn set_view_mode_keeps_2d_camera_active_until_switching_to_3d() {
    use acacia_editor_host::viewport_contract::ViewportViewMode;
    use acacia_editor_host::world_view::view_2d::WorldView2d;
    use std::cell::Cell;
    use std::rc::Rc;

    struct MockView2d {
        camera: Entity,
        configured: Rc<Cell<bool>>,
        disabled: Rc<Cell<bool>>,
    }

    impl WorldView2d for MockView2d {
        fn camera(&self) -> Entity {
            self.camera
        }
        fn active(&self, _world: &acacia_ecs::World) -> bool {
            !self.disabled.get()
        }
        fn configure(&mut self, _world: &mut acacia_ecs::World, _size: [u32; 2]) {
            self.configured.set(true);
        }
        fn disable(&mut self, _world: &mut acacia_ecs::World) {
            self.disabled.set(true);
        }
        fn bounds(&self, _world: &acacia_ecs::World, _size: [u32; 2]) -> Option<acacia_core::Aabb2D> {
            None
        }
        fn pan(&mut self, _world: &acacia_ecs::World, _dx: f32, _dy: f32, _size: [u32; 2]) {}
        fn zoom(&mut self, _world: &acacia_ecs::World, _factor: f32, _size: [u32; 2]) {}
        fn fly(&mut self, _world: &acacia_ecs::World, _direction: Vec3, _dt: f32, _size: [u32; 2]) {}
        fn frame(&mut self, _world: &acacia_ecs::World, _size: [u32; 2], _center: Vec2, _height: Option<f32>) {}
        fn screen_to_world(&self, _world: &acacia_ecs::World, _size: [u32; 2], _point: Vec2) -> Option<Vec2> {
            None
        }
        fn render_alone(&self, _world: &mut acacia_ecs::World, _alone: bool) {}
        fn runtime_background(&self, _world: &acacia_ecs::World) -> Option<[f32; 4]> {
            None
        }
        fn tone_mapped(&self, _world: &acacia_ecs::World) -> bool {
            false
        }
        fn runtime_camera_status(&self, _world: &acacia_ecs::World, _output: &str) -> Option<String> {
            None
        }
        fn runtime_camera_count(&self, _world: &acacia_ecs::World) -> usize {
            0
        }
        fn runtime_camera_bounds(
            &self,
            _world: &acacia_ecs::World,
            _size: [u32; 2],
        ) -> Option<(Entity, acacia_core::Aabb2D)> {
            None
        }
        fn camera_bounds(
            &self,
            _world: &acacia_ecs::World,
            _entity: Entity,
            _size: [u32; 2],
        ) -> Option<acacia_core::Aabb2D> {
            None
        }
        fn camera_guides(&self, _world: &acacia_ecs::World, _size: [u32; 2]) -> Vec<(Entity, acacia_core::Aabb2D)> {
            Vec::new()
        }
        fn select_composition(&self, _world: &mut acacia_ecs::World, _enabled: bool) -> bool {
            false
        }
        fn has_surface(&self, _world: &acacia_ecs::World) -> bool {
            false
        }
        fn position(&self) -> Vec2 {
            Vec2::ZERO
        }
        fn world_height(&self) -> Option<f32> {
            None
        }
    }

    let mut renderer = ViewportRenderer::new_without_gpu(32, 32);
    let cam = renderer.app.world.spawn();
    let configured = Rc::new(Cell::new(false));
    let disabled = Rc::new(Cell::new(false));
    renderer.view_2d = Some(Box::new(MockView2d {
        camera: cam,
        configured: Rc::clone(&configured),
        disabled: Rc::clone(&disabled),
    }));
    renderer.set_view_mode(ViewportViewMode::D2);
    assert!(!disabled.get());
    let target = renderer.target.clone();
    let _ = renderer.render_to_target(
        acacia_editor::viewport::ViewportSurfaceKind::EditorWorld,
        target.clone(),
    );
    assert!(configured.get(), "2D render prepares the 2D editor camera");

    renderer.set_view_mode(ViewportViewMode::D3);
    assert!(disabled.get());
    disabled.set(false);
    let _ = renderer.render_to_target(acacia_editor::viewport::ViewportSurfaceKind::EditorWorld, target);
    assert!(disabled.get(), "3D render disables the 2D editor camera");
}

#[test]
fn world_view_guides_2d_picking_bounds_and_trait_delegates() {
    use acacia_editor_host::viewport_contract::ViewportViewMode;
    use acacia_editor_host::world_view::WorldView;
    use acacia_editor_host::world_view::extensions::{WorldViewContext, WorldViewExtension, WorldViewGuidePainter};
    use acacia_editor_host::world_view::view_2d::WorldView2d;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct GuideAndSelectionExt {
        selection: Rc<RefCell<Option<String>>>,
    }

    impl WorldViewExtension for GuideAndSelectionExt {
        fn set_ui_selection(&mut self, id: Option<String>) {
            *self.selection.borrow_mut() = id;
        }
        fn draw_guides(&self, _context: &WorldViewContext<'_>, painter: &mut dyn WorldViewGuidePainter) {
            painter.screen_rectangle([1, 2, 3, 4], [255; 4]);
        }
    }

    struct CaptureFrameView2d {
        camera: Entity,
        framed: Rc<RefCell<Option<Vec2>>>,
    }

    impl WorldView2d for CaptureFrameView2d {
        fn camera(&self) -> Entity {
            self.camera
        }
        fn active(&self, _world: &acacia_ecs::World) -> bool {
            true
        }
        fn configure(&mut self, _world: &mut acacia_ecs::World, _size: [u32; 2]) {}
        fn disable(&mut self, _world: &mut acacia_ecs::World) {}
        fn bounds(&self, _world: &acacia_ecs::World, _size: [u32; 2]) -> Option<acacia_core::Aabb2D> {
            None
        }
        fn pan(&mut self, _world: &acacia_ecs::World, _dx: f32, _dy: f32, _size: [u32; 2]) {}
        fn zoom(&mut self, _world: &acacia_ecs::World, _factor: f32, _size: [u32; 2]) {}
        fn fly(&mut self, _world: &acacia_ecs::World, _direction: Vec3, _dt: f32, _size: [u32; 2]) {}
        fn frame(&mut self, _world: &acacia_ecs::World, _size: [u32; 2], center: Vec2, _height: Option<f32>) {
            *self.framed.borrow_mut() = Some(center);
        }
        fn screen_to_world(&self, _world: &acacia_ecs::World, _size: [u32; 2], _point: Vec2) -> Option<Vec2> {
            None
        }
        fn render_alone(&self, _world: &mut acacia_ecs::World, _alone: bool) {}
        fn runtime_background(&self, _world: &acacia_ecs::World) -> Option<[f32; 4]> {
            None
        }
        fn tone_mapped(&self, _world: &acacia_ecs::World) -> bool {
            false
        }
        fn runtime_camera_status(&self, _world: &acacia_ecs::World, _output: &str) -> Option<String> {
            None
        }
        fn runtime_camera_count(&self, _world: &acacia_ecs::World) -> usize {
            0
        }
        fn runtime_camera_bounds(
            &self,
            _world: &acacia_ecs::World,
            _size: [u32; 2],
        ) -> Option<(Entity, acacia_core::Aabb2D)> {
            None
        }
        fn camera_bounds(
            &self,
            _world: &acacia_ecs::World,
            _entity: Entity,
            _size: [u32; 2],
        ) -> Option<acacia_core::Aabb2D> {
            None
        }
        fn camera_guides(&self, _world: &acacia_ecs::World, _size: [u32; 2]) -> Vec<(Entity, acacia_core::Aabb2D)> {
            Vec::new()
        }
        fn select_composition(&self, _world: &mut acacia_ecs::World, _enabled: bool) -> bool {
            false
        }
        fn has_surface(&self, _world: &acacia_ecs::World) -> bool {
            false
        }
        fn position(&self) -> Vec2 {
            Vec2::ZERO
        }
        fn world_height(&self) -> Option<f32> {
            None
        }
    }

    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    let recorded_selection = Rc::new(RefCell::new(None));
    renderer.extensions.push(Box::new(GuideAndSelectionExt {
        selection: Rc::clone(&recorded_selection),
    }));
    assert_eq!(renderer.screen_guide_rectangles(), vec![[1, 2, 3, 4]]);
    <ViewportRenderer as WorldView>::set_ui_selection_highlight(&mut renderer, Some("elem".into()));
    assert_eq!(recorded_selection.borrow().as_deref(), Some("elem"));

    let profiling_initial = renderer.profiling_enabled();
    renderer.set_profiling_enabled(!profiling_initial);
    assert_eq!(renderer.profiling_enabled(), !profiling_initial);
    renderer.set_profiling_enabled(profiling_initial);
    assert_eq!(renderer.profiling_enabled(), profiling_initial);

    let framed = Rc::new(RefCell::new(None));
    let cam = renderer.app.world.spawn();
    renderer.view_2d = Some(Box::new(CaptureFrameView2d {
        camera: cam,
        framed: Rc::clone(&framed),
    }));
    renderer.set_view_mode(ViewportViewMode::D2);
    assert_eq!(
        <ViewportRenderer as WorldView>::pick_node_at(&renderer, 32.0, 32.0),
        None
    );

    let node_entity = renderer.app.world.spawn();
    renderer.app.world.add_component(
        node_entity,
        LocalTransform2D {
            position: Vec2::new(4.0, 6.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    renderer.entity_to_node.insert(node_entity, "node-2d".into());
    assert!(renderer.frame_node_bounds("node-2d", Vec3::new(2.0, 0.0, 0.0), Vec3::ONE));
    assert_eq!(*framed.borrow(), Some(Vec2::new(6.0, 6.0)));

    renderer.set_view_mode(ViewportViewMode::D3);
    install_test_view_3d(&mut renderer, None, 0);
    gizmo::node_at(&mut renderer, "empty-3d", Vec3::new(5.0, 6.0, 7.0));
    assert!(<ViewportRenderer as WorldView>::frame_node(&mut renderer, "empty-3d"));
    let (_, dir_before) = renderer.ray_at(32.0, 32.0);
    <ViewportRenderer as WorldView>::look_view(&mut renderer, 12.0, 0.0);
    assert_ne!(renderer.ray_at(32.0, 32.0).1, dir_before);
    let eye_before = renderer.editor_camera.eye();
    <ViewportRenderer as WorldView>::zoom_view(&mut renderer, 1.5);
    assert_ne!(renderer.editor_camera.eye(), eye_before);
    let (origin, dir) = <ViewportRenderer as WorldView>::ray_at(&renderer, 32.0, 32.0);
    assert_ne!(origin, [1.0; 3]);
    assert_ne!(dir, [-1.0; 3]);
    <ViewportRenderer as WorldView>::resize_display(&mut renderer, 64, 64, 2.0);
    assert_eq!(<ViewportRenderer as WorldView>::scale_factor(&renderer), 2.0);
}

/// A 2D view of the world from (0, 0) to (32, 32) that outlines `cameras`.
#[cfg(test)]
struct CameraGuideView2d {
    camera: Entity,
    cameras: Vec<(Entity, acacia_core::Aabb2D)>,
}

#[cfg(test)]
impl acacia_editor_host::world_view::view_2d::WorldView2d for CameraGuideView2d {
    fn camera(&self) -> Entity {
        self.camera
    }
    fn active(&self, _world: &acacia_ecs::World) -> bool {
        true
    }
    fn configure(&mut self, _world: &mut acacia_ecs::World, _size: [u32; 2]) {}
    fn disable(&mut self, _world: &mut acacia_ecs::World) {}
    fn bounds(&self, _world: &acacia_ecs::World, _size: [u32; 2]) -> Option<acacia_core::Aabb2D> {
        Some(acacia_core::Aabb2D::new(Vec2::ZERO, Vec2::splat(32.0)))
    }
    fn pan(&mut self, _world: &acacia_ecs::World, _dx: f32, _dy: f32, _size: [u32; 2]) {}
    fn zoom(&mut self, _world: &acacia_ecs::World, _factor: f32, _size: [u32; 2]) {}
    fn fly(&mut self, _world: &acacia_ecs::World, _direction: Vec3, _dt: f32, _size: [u32; 2]) {}
    fn frame(&mut self, _world: &acacia_ecs::World, _size: [u32; 2], _center: Vec2, _height: Option<f32>) {}
    fn screen_to_world(&self, _world: &acacia_ecs::World, _size: [u32; 2], _point: Vec2) -> Option<Vec2> {
        None
    }
    fn render_alone(&self, _world: &mut acacia_ecs::World, _alone: bool) {}
    fn runtime_background(&self, _world: &acacia_ecs::World) -> Option<[f32; 4]> {
        None
    }
    fn tone_mapped(&self, _world: &acacia_ecs::World) -> bool {
        false
    }
    fn runtime_camera_status(&self, _world: &acacia_ecs::World, _output: &str) -> Option<String> {
        None
    }
    fn runtime_camera_count(&self, _world: &acacia_ecs::World) -> usize {
        self.cameras.len()
    }
    fn runtime_camera_bounds(
        &self,
        _world: &acacia_ecs::World,
        _size: [u32; 2],
    ) -> Option<(Entity, acacia_core::Aabb2D)> {
        None
    }
    fn camera_bounds(
        &self,
        _world: &acacia_ecs::World,
        _entity: Entity,
        _size: [u32; 2],
    ) -> Option<acacia_core::Aabb2D> {
        None
    }
    fn camera_guides(&self, _world: &acacia_ecs::World, _size: [u32; 2]) -> Vec<(Entity, acacia_core::Aabb2D)> {
        self.cameras.clone()
    }
    fn select_composition(&self, _world: &mut acacia_ecs::World, _enabled: bool) -> bool {
        false
    }
    fn has_surface(&self, _world: &acacia_ecs::World) -> bool {
        true
    }
    fn position(&self) -> Vec2 {
        Vec2::splat(16.0)
    }
    fn world_height(&self) -> Option<f32> {
        Some(32.0)
    }
}

/// The overlay the authoring guides of `renderer` paint.
#[cfg(test)]
fn authoring_guides(renderer: &ViewportRenderer) -> OverlayMarks {
    let mut marks = OverlayMarks::new(32, 32);
    renderer.draw_authoring_guides(&mut marks);
    marks
}

#[test]
fn hiding_the_camera_gizmos_hides_the_2d_camera_rectangles() {
    use acacia_core::Aabb2D;
    use acacia_gizmos::{GizmoConfigStore, GizmoGroup};

    let mut renderer = ViewportRenderer::new_without_gpu(32, 32);
    let camera = renderer.app.world.spawn();
    renderer.view_2d = Some(Box::new(CameraGuideView2d {
        camera,
        cameras: vec![(camera, Aabb2D::new(Vec2::splat(8.0), Vec2::splat(24.0)))],
    }));
    assert!(!authoring_guides(&renderer).is_empty(), "the camera's rectangle shows");

    renderer
        .app
        .world
        .get_resource_mut::<GizmoConfigStore>()
        .expect("the World View draws gizmos")
        .set_group_enabled(GizmoGroup::CAMERAS, false);
    assert!(authoring_guides(&renderer).is_empty(), "hiding the cameras hides it");
}

#[test]
fn every_selected_2d_camera_rectangle_takes_the_accent() {
    use acacia_core::Aabb2D;
    use acacia_editor_theme::viewport::{ViewportPalette, rgba_u8};

    let mut renderer = ViewportRenderer::new_without_gpu(32, 32);
    let editor_camera = renderer.app.world.spawn();
    let rects = [
        Aabb2D::new(Vec2::new(2.0, 2.0), Vec2::new(8.0, 8.0)),
        Aabb2D::new(Vec2::new(12.0, 12.0), Vec2::new(18.0, 18.0)),
        Aabb2D::new(Vec2::new(22.0, 22.0), Vec2::new(28.0, 28.0)),
    ];
    let cameras: Vec<(Entity, Aabb2D)> = rects
        .into_iter()
        .enumerate()
        .map(|(index, rect)| {
            let entity = renderer.app.world.spawn();
            renderer.entity_to_node.insert(entity, format!("camera-{index}"));
            (entity, rect)
        })
        .collect();
    renderer.view_2d = Some(Box::new(CameraGuideView2d {
        camera: editor_camera,
        cameras,
    }));
    renderer.set_selection(&["camera-0".to_owned(), "camera-1".to_owned()]);

    let mut frame = vec![0; 32 * 32 * 4];
    authoring_guides(&renderer).paint(&mut frame, None);
    let pixel = |x: usize, y: usize| {
        let at = (y * 32 + x) * 4;
        [frame[at], frame[at + 1], frame[at + 2], frame[at + 3]]
    };
    let palette = ViewportPalette::from_theme();
    // The middle of each rectangle's top edge, with the view's y pointing
    // down.
    let top = |rect: Aabb2D| pixel(((rect.min.x + rect.max.x) * 0.5) as usize, 32 - rect.max.y as usize);
    let painted = |color| {
        let mut marks = OverlayMarks::new(1, 1);
        marks.line((0, 0), (0, 0), rgba_u8(color));
        let mut one = vec![0; 4];
        marks.paint(&mut one, None);
        [one[0], one[1], one[2], one[3]]
    };
    assert_eq!(top(rects[0]), painted(palette.guide(true)));
    assert_eq!(top(rects[1]), painted(palette.guide(true)));
    assert_eq!(top(rects[2]), painted(palette.guide(false)));
    assert_ne!(painted(palette.guide(true)), painted(palette.guide(false)));
}

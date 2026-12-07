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
fn set_view_mode_keeps_2d_camera_active_until_switching_to_3d() {
    use acacia_editor_host::viewport_contract::ViewportViewMode;
    use acacia_editor_host::world_view::view_2d::WorldView2d;
    use std::cell::Cell;
    use std::rc::Rc;

    struct MockView2d {
        camera: Entity,
        disabled: Rc<Cell<bool>>,
    }

    impl WorldView2d for MockView2d {
        fn camera(&self) -> Entity {
            self.camera
        }
        fn active(&self, _world: &acacia_ecs::World) -> bool {
            !self.disabled.get()
        }
        fn configure(&mut self, _world: &mut acacia_ecs::World, _size: [u32; 2]) {}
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
    let disabled = Rc::new(Cell::new(false));
    renderer.view_2d = Some(Box::new(MockView2d {
        camera: cam,
        disabled: Rc::clone(&disabled),
    }));
    renderer.set_view_mode(ViewportViewMode::D2);
    assert!(!disabled.get());
    renderer.set_view_mode(ViewportViewMode::D3);
    assert!(disabled.get());
}

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use acacia_editor_host::render_coordinator::RenderCoordinator;
use acacia_editor_host::world_view::extensions::WorldViewGuidePainter;

use super::ViewportRenderer;

type Action = Box<dyn FnOnce(&mut ViewportRenderer)>;
type Observation = Box<dyn FnMut(&ViewportRenderer)>;

#[derive(Default)]
struct ScreenGuideRectangles(Vec<[u32; 4]>);

impl WorldViewGuidePainter for ScreenGuideRectangles {
    fn shows(&self, _: acacia_editor_protocol::viewport::GizmoKind) -> bool {
        true
    }

    fn rectangle_2d(&mut self, _: [f32; 4], _: &acacia_ecs::WorldTransform2D, _: glam::Vec2, _: [u8; 4]) {}

    fn rectangle_3d(&mut self, _: &acacia_ecs::WorldTransform3D, _: glam::Vec2, _: [u8; 4]) {}

    fn segment_3d(&mut self, _: glam::Vec3, _: glam::Vec3, _: [u8; 4]) {}

    fn screen_rectangle(&mut self, rect: [u32; 4], _: [u8; 4]) {
        self.0.push(rect);
    }

    fn screen_line(&mut self, _: [f32; 2], _: [f32; 2], _: f32, _: [u8; 4]) {}

    fn screen_disc(&mut self, _: [f32; 2], _: f32, _: [u8; 4]) {}

    fn screen_ring(&mut self, _: [f32; 2], _: f32, _: f32, _: [u8; 4]) {}
}

#[derive(Default)]
struct Hooks {
    actions: Vec<Action>,
    observations: Vec<Observation>,
}

#[derive(Clone, Default)]
pub struct WorldViewProbe(Rc<RefCell<Hooks>>);

impl WorldViewProbe {
    pub fn with_viewport(&self, render: &RenderCoordinator, action: impl FnOnce(&mut ViewportRenderer) + 'static) {
        let completed = Rc::new(Cell::new(false));
        let observed = Rc::clone(&completed);
        self.0.borrow_mut().actions.push(Box::new(move |view| {
            action(view);
            observed.set(true);
        }));
        render.set_viewport_selection(&render.viewport_selection());
        assert!(completed.get(), "the probe must control this coordinator's viewport");
    }
}

impl ViewportRenderer {
    #[doc(hidden)]
    pub fn screen_guide_rectangles(&self) -> Vec<[u32; 4]> {
        let mut painter = ScreenGuideRectangles::default();
        self.draw_extension_guides(&mut painter);
        painter.0
    }

    /// The shapes the active editor tool last handed the view to draw.
    #[doc(hidden)]
    pub fn tool_shapes(&self) -> &[acacia_editor_protocol::viewport::ToolShape] {
        &self.tool_shapes
    }

    /// The declarative handles the active editor tool last handed the view to draw.
    #[doc(hidden)]
    pub fn tool_handles(&self) -> &[acacia_editor_protocol::viewport::ToolHandle] {
        &self.tool_handles
    }

    pub fn probe(&mut self) -> WorldViewProbe {
        self.probe.get_or_insert_with(WorldViewProbe::default).clone()
    }

    pub fn observe<T: 'static>(&mut self, mut read: impl FnMut(&Self) -> T + 'static) -> Rc<RefCell<T>> {
        let probe = self.probe();
        let value = Rc::new(RefCell::new(read(self)));
        let observed = Rc::clone(&value);
        probe.0.borrow_mut().observations.push(Box::new(move |view| {
            *observed.borrow_mut() = read(view);
        }));
        value
    }

    pub(super) fn apply_probe_actions(&mut self) {
        let Some(probe) = self.probe.clone() else {
            return;
        };
        let actions = std::mem::take(&mut probe.0.borrow_mut().actions);
        for action in actions {
            action(self);
        }
    }

    pub(super) fn publish_probe_observations(&self) {
        let Some(probe) = self.probe.clone() else {
            return;
        };
        for observation in &mut probe.0.borrow_mut().observations {
            observation(self);
        }
    }
}

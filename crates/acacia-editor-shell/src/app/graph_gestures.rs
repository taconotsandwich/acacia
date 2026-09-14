use std::{cell::RefCell, rc::Rc};

use acacia_editor_host::graph_surface::gesture::{
    zoom_graph_at, GraphGesture, GraphGesturePreview, GraphPress,
};
use slint::{Color, ComponentHandle};

use super::{
    action_surface::{ActionSurface, SurfaceHandle},
    graph_surface::graph_guide_rows,
    ActionContext,
};
use crate::{GraphContract, GraphPointerEnd, GraphPointerPreview};

pub(super) fn wire_graph_gestures(surface: ActionSurface<'_>, actions: &ActionContext) {
    let graph = surface.global::<GraphContract>();
    let gesture = Rc::new(RefCell::new(GraphGesture::default()));
    graph.on_graph_pointer_begin({
        let actions = actions.clone();
        let gesture = gesture.clone();
        move |kind, id, x, y, additive| {
            let press = match kind {
                0 => GraphPress::Canvas,
                1 => GraphPress::Pan {
                    context_menu: false,
                },
                2 => GraphPress::Pan { context_menu: true },
                3 => GraphPress::Node(id.to_string()),
                4 => GraphPress::Port(id.to_string()),
                _ => return GraphPointerPreview::default(),
            };
            project(gesture.borrow_mut().begin(
                &actions.session().borrow(),
                actions.ui().graph_surface(),
                press,
                [x, y],
                additive,
            ))
        }
    });
    graph.on_graph_minimap_begin({
        let actions = actions.clone();
        let gesture = gesture.clone();
        move |x, y, width, height| {
            project(gesture.borrow_mut().begin(
                &actions.session().borrow(),
                actions.ui().graph_surface(),
                GraphPress::Center {
                    viewport: [width, height],
                },
                [x, y],
                false,
            ))
        }
    });
    graph.on_graph_pointer_moved({
        let actions = actions.clone();
        let gesture = gesture.clone();
        move |x, y| {
            project(
                gesture
                    .borrow_mut()
                    .update(actions.ui().graph_surface(), [x, y]),
            )
        }
    });
    graph.on_graph_pointer_end({
        let actions = actions.clone();
        let gesture = gesture.clone();
        let weak = surface.main_window().as_weak();
        let handle = surface.handle();
        move |x, y, cancelled| {
            let end = gesture.borrow_mut().finish(
                &mut actions.session().borrow_mut(),
                actions.ui().graph_surface(),
                [x, y],
                cancelled,
            );
            clear_preview(&handle);
            if let (Some(window), Some(command)) = (weak.upgrade(), end.command) {
                super::apply_refresh(&window, &actions, &command.refresh_hints);
            }
            GraphPointerEnd {
                context_menu: end.context_menu,
                rejected_port: end.rejected_port.into(),
            }
        }
    });
    graph.on_graph_zoom_at({
        let actions = actions.clone();
        let weak = surface.main_window().as_weak();
        move |zoom, x, y| {
            let result = zoom_graph_at(&mut actions.session().borrow_mut(), zoom, [x, y]);
            if let (Some(window), Some(command)) = (weak.upgrade(), result) {
                super::apply_refresh(&window, &actions, &command.refresh_hints);
            }
        }
    });
    graph.on_graph_ports_compatible({
        let actions = actions.clone();
        move |from, to| {
            actions
                .session()
                .borrow()
                .graph_ports_can_connect(&from, &to)
        }
    });
}

fn clear_preview(handle: &SurfaceHandle) {
    match handle {
        SurfaceHandle::Main(weak) => {
            if let Some(window) = weak.upgrade() {
                window
                    .global::<GraphContract>()
                    .set_graph_gesture(GraphPointerPreview::default());
            }
        }
        SurfaceHandle::Floating(weak) => {
            if let Some(window) = weak.upgrade() {
                window
                    .global::<GraphContract>()
                    .set_graph_gesture(GraphPointerPreview::default());
            }
        }
    }
}

fn project(preview: GraphGesturePreview) -> GraphPointerPreview {
    let mut projected = GraphPointerPreview {
        guides: graph_guide_rows(&preview.guides),
        ..Default::default()
    };
    if let Some(pan) = preview.pan {
        projected.pan_active = true;
        projected.pan_x = pan[0];
        projected.pan_y = pan[1];
    }
    if let Some((id, position)) = preview.node {
        projected.node_id = id.into();
        projected.node_x = position[0];
        projected.node_y = position[1];
    }
    if let Some(band) = preview.marquee {
        projected.marquee_active = true;
        projected.marquee_x = band.x;
        projected.marquee_y = band.y;
        projected.marquee_width = band.width;
        projected.marquee_height = band.height;
    }
    if let Some(wire) = preview.wire {
        projected.wire_active = true;
        projected.wire_source = wire.source.into();
        projected.wire_x = wire.origin[0];
        projected.wire_y = wire.origin[1];
        projected.wire_cursor_x = wire.cursor[0];
        projected.wire_cursor_y = wire.cursor[1];
        projected.wire_output = wire.output;
        projected.wire_tint = Color::from_rgb_u8(wire.tint[0], wire.tint[1], wire.tint[2]);
    }
    projected
}

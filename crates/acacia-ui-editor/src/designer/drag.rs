//! Drag state machine and non-drifting CSS move/resize property calculation
//! for the Visual Designer.

use super::{
    DesignerDropPosition, DesignerElement, DesignerLength, DesignerPosition, ReorderDropTarget, ResizeHandle,
    StageTransform, find_element, find_reorder_target, hit_test_elements,
};

const DRAG_THRESHOLD_HOST_PX: f32 = 4.0;
const MIN_ELEMENT_EXTENT_PX: f32 = 8.0;
const HANDLE_HIT_RADIUS_HOST_PX: f32 = 6.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DesignerModifiers {
    pub shift: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragMode {
    Move,
    Resize(ResizeHandle),
    Reorder,
}

/// Overlay feedback reported during pointer tracking / drag.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesignerOverlay {
    /// Overrides the selected element's rectangle while moving or resizing.
    pub live_selection_rect: Option<[f32; 4]>,
    /// Drop indicator rectangle when a reorder/reparent target is active.
    pub live_drop_rect: Option<[f32; 4]>,
    /// Authored id of the element currently under the pointer (when idle).
    pub hover_id: Option<String>,
    /// Suggested cursor name for the preview viewport.
    pub cursor: &'static str,
}

/// Committed action returned when a press/drag finishes cleanly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DesignerCommit {
    Select(Option<String>),
    StyleUpdates {
        element_id: String,
        properties: Vec<(String, String)>,
        label: String,
    },
    Reorder {
        element_id: String,
        target_id: String,
        position: DesignerDropPosition,
    },
}

/// Whether the designer claimed a pointer press event or left it to pan/zoom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DesignerPressAction {
    Consumed { select_now: Option<String> },
    PassThrough,
}

#[derive(Clone, Debug)]
enum ActiveGesture {
    PendingBlank {
        start_host: [f32; 2],
    },
    PendingElement {
        element: DesignerElement,
        start_host: [f32; 2],
        start_canvas: [f32; 2],
    },
    DraggingMove {
        element: DesignerElement,
        start_canvas: [f32; 2],
        current_canvas: [f32; 2],
        reorder: Option<ReorderDropTarget>,
    },
    DraggingResize {
        element: DesignerElement,
        handle: ResizeHandle,
        start_canvas: [f32; 2],
    },
}

/// Stateful pointer gesture controller for one visual designer preview pane.
#[derive(Clone, Debug, Default)]
pub struct DesignerController {
    gesture: Option<ActiveGesture>,
}

impl DesignerController {
    pub fn is_dragging(&self) -> bool {
        matches!(
            self.gesture,
            Some(ActiveGesture::DraggingMove { .. } | ActiveGesture::DraggingResize { .. })
        )
    }

    pub fn cancel(&mut self) -> bool {
        self.gesture.take().is_some()
    }

    /// Begin a primary pointer press on `#asset-preview-input`.
    pub fn press_primary(
        &mut self,
        elements: &[DesignerElement],
        selected_id: &str,
        stage: StageTransform,
        window_point: [f32; 2],
    ) -> DesignerPressAction {
        let host_point = stage.window_to_host(window_point);
        if let Some(selected) = find_element(elements, selected_id) {
            let selection_host = stage.canvas_rect_to_host(selected.rect);
            if let Some(handle) = ResizeHandle::hit_test(selection_host, host_point, HANDLE_HIT_RADIUS_HOST_PX) {
                let start_canvas = stage.host_to_canvas(host_point);
                self.gesture = Some(ActiveGesture::DraggingResize {
                    element: selected.clone(),
                    handle,
                    start_canvas,
                });
                return DesignerPressAction::Consumed { select_now: None };
            }
        }

        let canvas_point = stage.host_to_canvas(host_point);
        if let Some(hit) = hit_test_elements(elements, canvas_point) {
            let select_now = (hit.id != selected_id).then(|| hit.id.clone());
            self.gesture = Some(ActiveGesture::PendingElement {
                element: hit.clone(),
                start_host: host_point,
                start_canvas: canvas_point,
            });
            return DesignerPressAction::Consumed { select_now };
        }

        self.gesture = Some(ActiveGesture::PendingBlank { start_host: host_point });
        DesignerPressAction::Consumed { select_now: None }
    }

    /// Advance hover highlight or active move/resize/reorder drag preview.
    pub fn move_pointer(
        &mut self,
        elements: &[DesignerElement],
        selected_id: &str,
        stage: StageTransform,
        window_point: [f32; 2],
        modifiers: DesignerModifiers,
    ) -> DesignerOverlay {
        let host_point = stage.window_to_host(window_point);
        let canvas_point = stage.host_to_canvas(host_point);

        if let Some(gesture) = self.gesture.take() {
            match gesture {
                ActiveGesture::PendingBlank { start_host } => {
                    if host_distance(start_host, host_point) <= DRAG_THRESHOLD_HOST_PX {
                        self.gesture = Some(ActiveGesture::PendingBlank { start_host });
                    }
                    return DesignerOverlay::default();
                }
                ActiveGesture::PendingElement {
                    element,
                    start_host,
                    start_canvas,
                } => {
                    if host_distance(start_host, host_point) <= DRAG_THRESHOLD_HOST_PX {
                        self.gesture = Some(ActiveGesture::PendingElement {
                            element,
                            start_host,
                            start_canvas,
                        });
                        return DesignerOverlay {
                            cursor: "move",
                            ..Default::default()
                        };
                    }
                    return self.advance_move(elements, element, start_canvas, canvas_point, modifiers);
                }
                ActiveGesture::DraggingMove {
                    element, start_canvas, ..
                } => {
                    return self.advance_move(elements, element, start_canvas, canvas_point, modifiers);
                }
                ActiveGesture::DraggingResize {
                    element,
                    handle,
                    start_canvas,
                } => {
                    let next_rect = resized_rect(
                        element.rect,
                        handle,
                        canvas_point[0] - start_canvas[0],
                        canvas_point[1] - start_canvas[1],
                    );
                    self.gesture = Some(ActiveGesture::DraggingResize {
                        element,
                        handle,
                        start_canvas,
                    });
                    return DesignerOverlay {
                        live_selection_rect: Some(next_rect),
                        cursor: handle.cursor_name(),
                        ..Default::default()
                    };
                }
            }
        }

        if let Some(selected) = find_element(elements, selected_id) {
            let selection_host = stage.canvas_rect_to_host(selected.rect);
            if let Some(handle) = ResizeHandle::hit_test(selection_host, host_point, HANDLE_HIT_RADIUS_HOST_PX) {
                return DesignerOverlay {
                    cursor: handle.cursor_name(),
                    ..Default::default()
                };
            }
        }

        let hover_id = hit_test_elements(elements, canvas_point)
            .filter(|element| element.id != selected_id)
            .map(|element| element.id.clone());
        let cursor = if hover_id.is_some()
            || find_element(elements, selected_id)
                .is_some_and(|selected| super::rect_contains(selected.rect, canvas_point))
        {
            "pointer"
        } else {
            "default"
        };
        DesignerOverlay {
            hover_id,
            cursor,
            ..Default::default()
        }
    }

    fn advance_move(
        &mut self,
        elements: &[DesignerElement],
        element: DesignerElement,
        start_canvas: [f32; 2],
        current_canvas: [f32; 2],
        modifiers: DesignerModifiers,
    ) -> DesignerOverlay {
        let allow_reorder = !modifiers.shift && (modifiers.alt || element.position == DesignerPosition::Static);
        let reorder = allow_reorder
            .then(|| find_reorder_target(elements, &element.id, current_canvas))
            .flatten();
        let dx = current_canvas[0] - start_canvas[0];
        let dy = current_canvas[1] - start_canvas[1];
        let live_rect = if reorder.is_some() {
            element.rect
        } else {
            [
                element.rect[0] + dx.round(),
                element.rect[1] + dy.round(),
                element.rect[2],
                element.rect[3],
            ]
        };
        let drop_rect = reorder.as_ref().map(|target| target.indicator_rect);
        self.gesture = Some(ActiveGesture::DraggingMove {
            element,
            start_canvas,
            current_canvas,
            reorder,
        });
        DesignerOverlay {
            live_selection_rect: Some(live_rect),
            live_drop_rect: drop_rect,
            cursor: "move",
            ..Default::default()
        }
    }

    /// Finalize a primary pointer release and return any selection or rewrite commit.
    pub fn release_primary(
        &mut self,
        stage: StageTransform,
        window_point: [f32; 2],
        modifiers: DesignerModifiers,
    ) -> Option<DesignerCommit> {
        let gesture = self.gesture.take()?;
        let host_point = stage.window_to_host(window_point);
        let canvas_point = stage.host_to_canvas(host_point);

        match gesture {
            ActiveGesture::PendingBlank { start_host } => (host_distance(start_host, host_point)
                <= DRAG_THRESHOLD_HOST_PX)
                .then_some(DesignerCommit::Select(None)),
            ActiveGesture::PendingElement { element, .. } => Some(DesignerCommit::Select(Some(element.id))),
            ActiveGesture::DraggingMove {
                element,
                start_canvas,
                current_canvas,
                reorder,
            } => {
                if let Some(target) = reorder {
                    return Some(DesignerCommit::Reorder {
                        element_id: element.id,
                        target_id: target.target_id,
                        position: target.position,
                    });
                }
                let final_pt =
                    if host_distance(stage.canvas_to_host(current_canvas), stage.canvas_to_host(canvas_point)) > 0.01 {
                        canvas_point
                    } else {
                        current_canvas
                    };
                let dx = final_pt[0] - start_canvas[0];
                let dy = final_pt[1] - start_canvas[1];
                let properties = compute_move_styles(&element, dx, dy, modifiers);
                (!properties.is_empty()).then(|| DesignerCommit::StyleUpdates {
                    element_id: element.id,
                    properties,
                    label: "Move UI element".to_string(),
                })
            }
            ActiveGesture::DraggingResize {
                element,
                handle,
                start_canvas,
                ..
            } => {
                let dx = canvas_point[0] - start_canvas[0];
                let dy = canvas_point[1] - start_canvas[1];
                let properties = compute_resize_styles(&element, handle, dx, dy);
                (!properties.is_empty()).then(|| DesignerCommit::StyleUpdates {
                    element_id: element.id,
                    properties,
                    label: "Resize UI element".to_string(),
                })
            }
        }
    }
}

/// Compute CSS style declarations for moving `element` by `(dx, dy)` in canvas
/// pixels without accumulating drift across successive drags.
pub fn compute_move_styles(
    element: &DesignerElement,
    dx: f32,
    dy: f32,
    _modifiers: DesignerModifiers,
) -> Vec<(String, String)> {
    let snapped_dx = if matches!(element.insets[0], DesignerLength::Percent(_))
        || matches!(element.insets[2], DesignerLength::Percent(_))
    {
        dx
    } else {
        dx.round()
    };
    let snapped_dy = if matches!(element.insets[1], DesignerLength::Percent(_))
        || matches!(element.insets[3], DesignerLength::Percent(_))
    {
        dy
    } else {
        dy.round()
    };
    if snapped_dx.abs() < 0.005 && snapped_dy.abs() < 0.005 {
        return Vec::new();
    }
    let mut updates = Vec::new();
    if element.position == DesignerPosition::Static {
        updates.push(("position".to_string(), "relative".to_string()));
    }
    let [_, _, cb_w, cb_h] = element.parent_content_rect;
    append_axis_move_updates(
        &mut updates,
        element.position,
        ("left", "right"),
        [element.insets[0], element.insets[2]],
        element.rect[0] - element.parent_content_rect[0],
        snapped_dx,
        cb_w,
    );
    append_axis_move_updates(
        &mut updates,
        element.position,
        ("top", "bottom"),
        [element.insets[1], element.insets[3]],
        element.rect[1] - element.parent_content_rect[1],
        snapped_dy,
        cb_h,
    );
    updates
}

/// Compute CSS style declarations for resizing `element` from `handle` by `(dx, dy)`.
pub fn compute_resize_styles(
    element: &DesignerElement,
    handle: ResizeHandle,
    dx: f32,
    dy: f32,
) -> Vec<(String, String)> {
    let next = resized_rect_raw(element.rect, handle, dx, dy);
    let eff_dx = if matches!(element.insets[0], DesignerLength::Percent(_))
        || matches!(element.insets[2], DesignerLength::Percent(_))
    {
        next[0] - element.rect[0]
    } else {
        (next[0] - element.rect[0]).round()
    };
    let eff_dy = if matches!(element.insets[1], DesignerLength::Percent(_))
        || matches!(element.insets[3], DesignerLength::Percent(_))
    {
        next[1] - element.rect[1]
    } else {
        (next[1] - element.rect[1]).round()
    };
    let eff_dw = if matches!(element.size[0], DesignerLength::Percent(_)) {
        next[2] - element.rect[2]
    } else {
        (next[2] - element.rect[2]).round()
    };
    let eff_dh = if matches!(element.size[1], DesignerLength::Percent(_)) {
        next[3] - element.rect[3]
    } else {
        (next[3] - element.rect[3]).round()
    };
    if eff_dx.abs() < 0.005 && eff_dy.abs() < 0.005 && eff_dw.abs() < 0.005 && eff_dh.abs() < 0.005 {
        return Vec::new();
    }

    let [_, _, cb_w, cb_h] = element.parent_content_rect;
    let mut updates = Vec::new();
    let mut needs_relative_pos = false;

    if (handle.affects_west() || handle.affects_east()) && eff_dw != 0.0 {
        let value = element.size[0].format_updated(element.rect[2], eff_dw, cb_w);
        updates.push(("width".to_string(), value));
    }
    if (handle.affects_north() || handle.affects_south()) && eff_dh != 0.0 {
        let value = element.size[1].format_updated(element.rect[3], eff_dh, cb_h);
        updates.push(("height".to_string(), value));
    }

    if (handle.affects_west() && eff_dx != 0.0) || (handle.affects_east() && eff_dw != 0.0) {
        needs_relative_pos |= append_axis_resize_inset_updates(
            &mut updates,
            element.position,
            ("left", "right"),
            [element.insets[0], element.insets[2]],
            element.rect[0] - element.parent_content_rect[0],
            handle.affects_west(),
            eff_dx,
            eff_dw,
            cb_w,
        );
    }
    if (handle.affects_north() && eff_dy != 0.0) || (handle.affects_south() && eff_dh != 0.0) {
        needs_relative_pos |= append_axis_resize_inset_updates(
            &mut updates,
            element.position,
            ("top", "bottom"),
            [element.insets[1], element.insets[3]],
            element.rect[1] - element.parent_content_rect[1],
            handle.affects_north(),
            eff_dy,
            eff_dh,
            cb_h,
        );
    }

    if needs_relative_pos {
        updates.insert(0, ("position".to_string(), "relative".to_string()));
    }
    updates
}

#[allow(clippy::too_many_arguments)]
fn append_axis_move_updates(
    updates: &mut Vec<(String, String)>,
    position: DesignerPosition,
    names: (&str, &str),
    insets: [DesignerLength; 2],
    rel_start_px: f32,
    delta_px: f32,
    container_extent_px: f32,
) {
    if delta_px == 0.0 {
        return;
    }
    let [start_len, end_len] = insets;
    let has_start = !matches!(start_len, DesignerLength::Auto);
    let has_end = !matches!(end_len, DesignerLength::Auto);
    let fallback_start = if position == DesignerPosition::Absolute {
        rel_start_px
    } else {
        0.0
    };
    if has_start && has_end {
        let start_val = start_len.resolve_px(container_extent_px, fallback_start);
        let end_val = end_len.resolve_px(container_extent_px, 0.0);
        updates.push((
            names.0.to_string(),
            start_len.format_updated(start_val, delta_px, container_extent_px),
        ));
        updates.push((
            names.1.to_string(),
            end_len.format_updated(end_val, -delta_px, container_extent_px),
        ));
    } else if !has_start && has_end {
        let end_val = end_len.resolve_px(container_extent_px, 0.0);
        updates.push((
            names.1.to_string(),
            end_len.format_updated(end_val, -delta_px, container_extent_px),
        ));
    } else {
        let start_val = start_len.resolve_px(container_extent_px, fallback_start);
        updates.push((
            names.0.to_string(),
            start_len.format_updated(start_val, delta_px, container_extent_px),
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn append_axis_resize_inset_updates(
    updates: &mut Vec<(String, String)>,
    position: DesignerPosition,
    names: (&str, &str),
    insets: [DesignerLength; 2],
    rel_start_px: f32,
    dragging_start_edge: bool,
    edge_dx: f32,
    extent_delta: f32,
    container_extent_px: f32,
) -> bool {
    let [start_len, end_len] = insets;
    let has_start = !matches!(start_len, DesignerLength::Auto);
    let has_end = !matches!(end_len, DesignerLength::Auto);
    let fallback_start = if position == DesignerPosition::Absolute {
        rel_start_px
    } else {
        0.0
    };

    if dragging_start_edge {
        if has_start || !has_end {
            let start_val = start_len.resolve_px(container_extent_px, fallback_start);
            updates.push((
                names.0.to_string(),
                start_len.format_updated(start_val, edge_dx, container_extent_px),
            ));
            return position == DesignerPosition::Static;
        }
    } else if !has_start && has_end && position == DesignerPosition::Absolute {
        let end_val = end_len.resolve_px(container_extent_px, 0.0);
        updates.push((
            names.1.to_string(),
            end_len.format_updated(end_val, -extent_delta, container_extent_px),
        ));
    }
    false
}

/// Compute clamped canvas `[x, y, w, h]` during a resize drag.
pub fn resized_rect(start: [f32; 4], handle: ResizeHandle, dx: f32, dy: f32) -> [f32; 4] {
    resized_rect_raw(start, handle, dx.round(), dy.round())
}

fn resized_rect_raw(start: [f32; 4], handle: ResizeHandle, dx: f32, dy: f32) -> [f32; 4] {
    let [mut x, mut y, mut w, mut h] = start;
    if handle.affects_west() {
        let max_x = start[0] + start[2] - MIN_ELEMENT_EXTENT_PX;
        x = (start[0] + dx).min(max_x);
        w = (start[0] + start[2] - x).max(MIN_ELEMENT_EXTENT_PX);
    } else if handle.affects_east() {
        w = (start[2] + dx).max(MIN_ELEMENT_EXTENT_PX);
    }
    if handle.affects_north() {
        let max_y = start[1] + start[3] - MIN_ELEMENT_EXTENT_PX;
        y = (start[1] + dy).min(max_y);
        h = (start[1] + start[3] - y).max(MIN_ELEMENT_EXTENT_PX);
    } else if handle.affects_south() {
        h = (start[3] + dy).max(MIN_ELEMENT_EXTENT_PX);
    }
    [x, y, w, h]
}

fn host_distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

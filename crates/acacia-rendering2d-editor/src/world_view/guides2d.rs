//! 2D World View guide overlays and handle gestures:
//! - Safe-frame corner brackets on non-`Free` `Camera2D` virtual reference
//!   rectangles.
//! - Selected `SpriteRenderer` pivot crosshair/ring, 9-slice inner border
//!   lines, and interactive drag handles for pivot and `Sliced`/`Tiled` size.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Vector4};
use std::collections::HashMap;
use std::sync::Arc;

use acacia_ecs::{Active, World, WorldTransform2D};
use acacia_editor::state::{BuiltinTool, EditorPanelSnapshot};
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewExtensionProvider, WorldViewGesture, WorldViewGuidePainter,
    WorldViewPointer, WorldViewPointerOutcome, WorldViewPointerPhase, WorldViewSurface,
};
use acacia_editor_protocol::viewport::GizmoKind;
use acacia_editor_theme::viewport::rgba_u8;
use acacia_render::ScreenSize;
use acacia_render2d::{Camera2D, Render2DSettings, Sprite, SpriteDrawMode, SpriteRenderer};
use glam::{Vec2, Vec4};

use super::picking::resolve_pick_sprite;
use super::view::{Editor2dCameraEntity, camera_2d_virtual_reference_rect, camera_position};
use crate::sprite_gesture::{PACKAGE, SpriteGesture};

const CORNER_TICK_PX: f32 = 10.0;
const PIVOT_RING_DIAMETER_PX: f32 = 10.0;
const PIVOT_RING_THICKNESS_PX: f32 = 1.5;
const PIVOT_CROSS_ARM_PX: f32 = 7.0;
const SIZE_HANDLE_DIAMETER_PX: f32 = 7.0;
const HANDLE_HIT_RADIUS_PX: f32 = 7.0;
const PIVOT_HIT_RADIUS_PX: f32 = 8.0;
const MIN_WORLD_SIZE: f32 = 0.01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpriteHandle {
    Pivot,
    Size { x: i8, y: i8 },
}

const SIZE_HANDLES: [(i8, i8); 8] = [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)];

#[derive(Clone, Debug)]
struct ActiveDrag {
    entity: Entity,
    node_id: String,
    handle: SpriteHandle,
    transform: WorldTransform2D,
    start_pivot: Vec2,
    start_size: Vec2,
    start_local: Vec2,
    current_pivot: Vec2,
    current_size: Vec2,
    ppu: f32,
}

pub(crate) struct Guides2dExtension {
    select_tool: bool,
    pixel_snap_2d: bool,
    drag: Option<ActiveDrag>,
}

impl Default for Guides2dExtension {
    fn default() -> Self {
        Self {
            select_tool: true,
            pixel_snap_2d: false,
            drag: None,
        }
    }
}

struct SelectedSprite {
    entity: Entity,
    node_id: String,
    transform: WorldTransform2D,
    renderer: SpriteRenderer,
    sprite: Arc<Sprite>,
    pivot: Vec2,
    size: Vec2,
}

impl Guides2dExtension {
    fn selected_sprite(&self, context: &WorldViewContext<'_>) -> Option<SelectedSprite> {
        if context.selection.len() != 1 {
            return None;
        }
        let node_id = &context.selection[0];
        let (&entity, _) = context.entity_to_node.iter().find(|(_, id)| *id == node_id)?;
        let renderer = context
            .world
            .query_one::<&SpriteRenderer, Active, ()>(entity)?
            .get()
            .clone();
        let transform = *context.world.get_component::<WorldTransform2D>(entity)?;
        let sprite = resolve_pick_sprite(context.world, entity, &renderer)?;
        let mut pivot = match renderer.pivot_mode() {
            acacia_render2d::PivotMode::Asset => sprite.pivot(),
            acacia_render2d::PivotMode::Override(pivot) => pivot,
        };
        let mut size = acacia_render2d::engine::effective_sprite_size_world(&renderer, &sprite);
        if let Some(drag) = self.drag.as_ref().filter(|drag| drag.entity == entity) {
            match drag.handle {
                SpriteHandle::Pivot => pivot = drag.current_pivot.to_script(),
                SpriteHandle::Size { .. } => size = drag.current_size,
            }
        }
        Some(SelectedSprite {
            entity,
            node_id: node_id.clone(),
            transform,
            renderer,
            sprite,
            pivot: pivot.to_glam(),
            size,
        })
    }

    fn draw_camera_brackets(&self, context: &WorldViewContext<'_>, painter: &mut dyn WorldViewGuidePainter) {
        if !painter.shows(GizmoKind::Camera) {
            return;
        }
        let screen = ScreenSize::new(context.info.width, context.info.height);
        let settings = Render2DSettings::from_world(context.world);
        let editor_cam = context.world.get_resource::<Editor2dCameraEntity>().map(|cam| cam.0);
        let scale = (context.info.scale_factor as f32).max(1.0);

        context.world.for_each_instance::<Camera2D>(Active, |entity, camera| {
            if Some(entity) == editor_cam {
                return;
            }
            let position = camera_position(context.world, entity);
            let Some(ref_rect) = camera_2d_virtual_reference_rect(camera, position, &screen, &settings) else {
                return;
            };
            let world_corners = [
                Vec2::new(ref_rect.min().x, ref_rect.max().y),
                Vec2::new(ref_rect.max().x, ref_rect.max().y),
                Vec2::new(ref_rect.max().x, ref_rect.min().y),
                Vec2::new(ref_rect.min().x, ref_rect.min().y),
            ];
            let Some(screen_corners) = project_quad(context, world_corners) else {
                return;
            };
            let color = rgba_u8(context.info.palette.guide(context.is_selected(entity)));
            draw_corner_brackets(painter, screen_corners, CORNER_TICK_PX * scale, scale, color);
        });
    }

    fn draw_selected_sprite_guides(&self, context: &WorldViewContext<'_>, painter: &mut dyn WorldViewGuidePainter) {
        let Some(selected) = self.selected_sprite(context) else {
            return;
        };
        let scale = (context.info.scale_factor as f32).max(1.0);
        let accent = rgba_u8(context.info.palette.accent);
        let slice_color = rgba_u8(context.info.palette.info);

        // Anchor quad using the un-dragged pivot during a pivot drag so the
        // crosshair visibly travels across the sprite quad.
        let quad_pivot = match &self.drag {
            Some(drag) if drag.entity == selected.entity && drag.handle == SpriteHandle::Pivot => drag.start_pivot,
            _ => selected.pivot,
        };
        let quad_point = |u: f32, v: f32| sprite_world_point(&selected.transform, selected.size, quad_pivot, u, v);

        let raw_border = selected.sprite.border().unwrap_or(Vector4::ZERO);
        let has_border = raw_border.x > 0.0 || raw_border.y > 0.0 || raw_border.z > 0.0 || raw_border.w > 0.0;
        if has_border || selected.renderer.draw_mode() == SpriteDrawMode::Sliced {
            draw_nine_slice_lines(
                context,
                painter,
                &quad_point,
                selected.size,
                raw_border.to_glam(),
                selected.sprite.pixels_per_unit(),
                scale,
                slice_color,
            );
        }

        if !self.select_tool {
            return;
        }

        if matches!(
            selected.renderer.draw_mode(),
            SpriteDrawMode::Sliced | SpriteDrawMode::Tiled
        ) {
            for (hx, hy) in SIZE_HANDLES {
                let u = f32::from(hx + 1) * 0.5;
                let v = f32::from(hy + 1) * 0.5;
                if let Some(pt) = context.projection.screen_point(quad_point(u, v).extend(0.0)) {
                    painter.screen_disc(pt, SIZE_HANDLE_DIAMETER_PX * scale, accent);
                }
            }
        }

        let pivot_world = quad_point(selected.pivot.x, selected.pivot.y);
        if let Some(center) = context.projection.screen_point(pivot_world.extend(0.0)) {
            painter.screen_ring(
                center,
                PIVOT_RING_DIAMETER_PX * scale,
                PIVOT_RING_THICKNESS_PX * scale,
                accent,
            );
            let arm = PIVOT_CROSS_ARM_PX * scale;
            painter.screen_line(
                [center[0] - arm, center[1]],
                [center[0] + arm, center[1]],
                scale,
                accent,
            );
            painter.screen_line(
                [center[0], center[1] - arm],
                [center[0], center[1] + arm],
                scale,
                accent,
            );
        }
    }

    fn press(&mut self, context: &WorldViewContext<'_>, cursor: Vec2) -> WorldViewPointerOutcome {
        if !self.select_tool {
            return WorldViewPointerOutcome::Ignored;
        }
        let Some(selected) = self.selected_sprite(context) else {
            return WorldViewPointerOutcome::Ignored;
        };
        let scale = (context.info.scale_factor as f32).max(1.0);
        let quad_point = |u: f32, v: f32| sprite_world_point(&selected.transform, selected.size, selected.pivot, u, v);

        let mut hit = None;
        if matches!(
            selected.renderer.draw_mode(),
            SpriteDrawMode::Sliced | SpriteDrawMode::Tiled
        ) {
            let max_dist = HANDLE_HIT_RADIUS_PX * scale;
            hit = SIZE_HANDLES
                .into_iter()
                .filter_map(|(hx, hy)| {
                    let u = f32::from(hx + 1) * 0.5;
                    let v = f32::from(hy + 1) * 0.5;
                    let pt = Vec2::from_array(context.projection.screen_point(quad_point(u, v).extend(0.0))?);
                    Some((SpriteHandle::Size { x: hx, y: hy }, pt.distance(cursor)))
                })
                .filter(|(_, dist)| *dist <= max_dist)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(handle, _)| handle);
        }
        if hit.is_none()
            && let Some(center) = context
                .projection
                .screen_point(selected.transform.position().to_glam().extend(0.0))
            && Vec2::from_array(center).distance(cursor) <= PIVOT_HIT_RADIUS_PX * scale
        {
            hit = Some(SpriteHandle::Pivot);
        }
        let Some(handle) = hit else {
            return WorldViewPointerOutcome::Ignored;
        };
        let Some(world_pt) = screen_to_world_2d(context, cursor) else {
            return WorldViewPointerOutcome::Ignored;
        };
        let Some(start_local) = world_to_sprite_local(&selected.transform, world_pt) else {
            return WorldViewPointerOutcome::Ignored;
        };
        let ppu = Render2DSettings::from_world(context.world)
            .ppu
            .0
            .abs()
            .max(f32::EPSILON);
        self.drag = Some(ActiveDrag {
            entity: selected.entity,
            node_id: selected.node_id,
            handle,
            transform: selected.transform,
            start_pivot: selected.pivot,
            start_size: selected.size,
            start_local,
            current_pivot: selected.pivot,
            current_size: selected.size,
            ppu,
        });
        WorldViewPointerOutcome::Captured
    }

    fn update_drag(&mut self, context: &WorldViewContext<'_>, cursor: Vec2) {
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        let Some(world_pt) = screen_to_world_2d(context, cursor) else {
            return;
        };
        let Some(local) = world_to_sprite_local(&drag.transform, world_pt) else {
            return;
        };
        let snap = self.pixel_snap_2d;
        match drag.handle {
            SpriteHandle::Pivot => {
                if drag.start_size.x <= f32::EPSILON || drag.start_size.y <= f32::EPSILON {
                    return;
                }
                let mut px = (local.x / drag.start_size.x + drag.start_pivot.x).clamp(0.0, 1.0);
                let mut py = (local.y / drag.start_size.y + drag.start_pivot.y).clamp(0.0, 1.0);
                if snap {
                    let px_steps = (drag.start_size.x * drag.ppu).max(1.0);
                    let py_steps = (drag.start_size.y * drag.ppu).max(1.0);
                    px = ((px * px_steps).round() / px_steps).clamp(0.0, 1.0);
                    py = ((py * py_steps).round() / py_steps).clamp(0.0, 1.0);
                }
                drag.current_pivot = Vec2::new(px, py);
            }
            SpriteHandle::Size { x, y } => {
                let min_size = if snap { 1.0 / drag.ppu } else { MIN_WORLD_SIZE };
                let mut next = drag.start_size;
                if x != 0 {
                    next.x = resized_axis(x, drag.start_size.x, drag.start_pivot.x, drag.start_local.x, local.x);
                    if snap {
                        let step = 1.0 / drag.ppu;
                        next.x = (next.x / step).round() * step;
                    }
                    next.x = next.x.max(min_size);
                }
                if y != 0 {
                    next.y = resized_axis(y, drag.start_size.y, drag.start_pivot.y, drag.start_local.y, local.y);
                    if snap {
                        let step = 1.0 / drag.ppu;
                        next.y = (next.y / step).round() * step;
                    }
                    next.y = next.y.max(min_size);
                }
                drag.current_size = next;
            }
        }
    }

    fn finish_drag(&mut self, context: &WorldViewContext<'_>, cursor: Vec2) -> WorldViewPointerOutcome {
        if self.drag.is_none() {
            return WorldViewPointerOutcome::Ignored;
        }
        self.update_drag(context, cursor);
        let drag = self.drag.take().expect("checked above");
        match drag.handle {
            SpriteHandle::Pivot => {
                if (drag.current_pivot - drag.start_pivot).length() <= 1e-5 {
                    return WorldViewPointerOutcome::Captured;
                }
                WorldViewPointerOutcome::Gesture(WorldViewGesture {
                    package: PACKAGE,
                    payload: SpriteGesture::SetPivot {
                        node_id: drag.node_id,
                        pivot: drag.current_pivot.to_array(),
                    }
                    .to_json(),
                })
            }
            SpriteHandle::Size { .. } => {
                if (drag.current_size - drag.start_size).length() <= 1e-5 {
                    return WorldViewPointerOutcome::Captured;
                }
                WorldViewPointerOutcome::Gesture(WorldViewGesture {
                    package: PACKAGE,
                    payload: SpriteGesture::SetSize {
                        node_id: drag.node_id,
                        size: drag.current_size.to_array(),
                    }
                    .to_json(),
                })
            }
        }
    }
}

impl WorldViewExtension for Guides2dExtension {
    fn sync_snapshot(
        &mut self,
        _world: &mut World,
        _entity_to_node: &HashMap<Entity, String>,
        snapshot: &EditorPanelSnapshot,
    ) {
        self.select_tool = snapshot.active_tool.builtin() == Some(BuiltinTool::Select);
        self.pixel_snap_2d = snapshot.presentation.pixel_snap_2d;
        if !self.select_tool {
            self.drag = None;
        }
    }

    fn draw_guides(&self, context: &WorldViewContext<'_>, painter: &mut dyn WorldViewGuidePainter) {
        if context.info.surface != WorldViewSurface::Editor || context.info.view_mode != ViewportViewMode::D2 {
            return;
        }
        self.draw_camera_brackets(context, painter);
        self.draw_selected_sprite_guides(context, painter);
    }

    fn pointer(&mut self, context: &WorldViewContext<'_>, pointer: WorldViewPointer) -> WorldViewPointerOutcome {
        if context.info.surface != WorldViewSurface::Editor || context.info.view_mode != ViewportViewMode::D2 {
            if pointer.phase == WorldViewPointerPhase::Cancel {
                self.drag = None;
            }
            return WorldViewPointerOutcome::Ignored;
        }
        let cursor = Vec2::from_array(pointer.position);
        match pointer.phase {
            WorldViewPointerPhase::Press => self.press(context, cursor),
            WorldViewPointerPhase::Drag => {
                if self.drag.is_none() {
                    return WorldViewPointerOutcome::Ignored;
                }
                self.update_drag(context, cursor);
                WorldViewPointerOutcome::Captured
            }
            WorldViewPointerPhase::Release => self.finish_drag(context, cursor),
            WorldViewPointerPhase::Cancel => {
                self.drag = None;
                WorldViewPointerOutcome::Ignored
            }
        }
    }
}

fn project_quad(context: &WorldViewContext<'_>, corners: [Vec2; 4]) -> Option<[[f32; 2]; 4]> {
    Some([
        context.projection.screen_point(corners[0].extend(0.0))?,
        context.projection.screen_point(corners[1].extend(0.0))?,
        context.projection.screen_point(corners[2].extend(0.0))?,
        context.projection.screen_point(corners[3].extend(0.0))?,
    ])
}

fn draw_corner_brackets(
    painter: &mut dyn WorldViewGuidePainter,
    corners: [[f32; 2]; 4],
    tick: f32,
    width: f32,
    color: [u8; 4],
) {
    let pts = corners.map(Vec2::from_array);
    let span_x = pts[0].distance(pts[1]);
    let span_y = pts[0].distance(pts[3]);
    let length = tick.min(span_x * 0.25).min(span_y * 0.25);
    if length <= 0.5 {
        return;
    }
    for i in 0..4 {
        let corner = pts[i];
        let prev = pts[(i + 3) % 4];
        let next = pts[(i + 1) % 4];
        if let Some(dir) = (prev - corner).try_normalize() {
            painter.screen_line(corner.to_array(), (corner + dir * length).to_array(), width, color);
        }
        if let Some(dir) = (next - corner).try_normalize() {
            painter.screen_line(corner.to_array(), (corner + dir * length).to_array(), width, color);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_nine_slice_lines(
    context: &WorldViewContext<'_>,
    painter: &mut dyn WorldViewGuidePainter,
    quad_point: &impl Fn(f32, f32) -> Vec2,
    size: Vec2,
    raw_border: Vec4,
    sprite_ppu: f32,
    thickness: f32,
    color: [u8; 4],
) {
    if size.x <= f32::EPSILON || size.y <= f32::EPSILON {
        return;
    }
    let ppu = sprite_ppu.abs().max(f32::EPSILON);
    let bl = raw_border.x.max(0.0) / ppu;
    let bb = raw_border.y.max(0.0) / ppu;
    let br = raw_border.z.max(0.0) / ppu;
    let bt = raw_border.w.max(0.0) / ppu;
    let (dl, dr) = if bl + br > size.x && bl + br > 0.0 {
        let scale = size.x / (bl + br);
        (bl * scale, br * scale)
    } else {
        (bl, br)
    };
    let (db, dt) = if bb + bt > size.y && bb + bt > 0.0 {
        let scale = size.y / (bb + bt);
        (bb * scale, bt * scale)
    } else {
        (bb, bt)
    };
    let u_left = (dl / size.x).clamp(0.0, 1.0);
    let u_right = (1.0 - dr / size.x).clamp(0.0, 1.0);
    let v_bottom = (db / size.y).clamp(0.0, 1.0);
    let v_top = (1.0 - dt / size.y).clamp(0.0, 1.0);

    let segments = [
        (quad_point(u_left, 0.0), quad_point(u_left, 1.0)),
        (quad_point(u_right, 0.0), quad_point(u_right, 1.0)),
        (quad_point(0.0, v_bottom), quad_point(1.0, v_bottom)),
        (quad_point(0.0, v_top), quad_point(1.0, v_top)),
    ];
    for (a, b) in segments {
        if let (Some(sa), Some(sb)) = (
            context.projection.screen_point(a.extend(0.0)),
            context.projection.screen_point(b.extend(0.0)),
        ) {
            painter.screen_line(sa, sb, thickness, color);
        }
    }
}

fn sprite_world_point(transform: &WorldTransform2D, size: Vec2, pivot: Vec2, u: f32, v: f32) -> Vec2 {
    let rotation = Vec2::from_angle(transform.rotation());
    let local = (Vec2::new(u, v) - pivot) * size * transform.scale().to_glam();
    transform.position().to_glam() + rotation.rotate(local)
}

fn world_to_sprite_local(transform: &WorldTransform2D, world_pt: Vec2) -> Option<Vec2> {
    let scale = transform.scale();
    if scale.x.abs() <= f32::EPSILON || scale.y.abs() <= f32::EPSILON {
        return None;
    }
    let rel = world_pt - transform.position().to_glam();
    let inv_rot = Vec2::from_angle(-transform.rotation());
    Some(inv_rot.rotate(rel) / scale.to_glam())
}

fn screen_to_world_2d(context: &WorldViewContext<'_>, cursor: Vec2) -> Option<Vec2> {
    let [min_x, min_y, max_x, max_y] = context.projection.rect_2d()?;
    let width = context.info.width.max(1) as f32;
    let height = context.info.height.max(1) as f32;
    Some(Vec2::new(
        min_x + (cursor.x / width) * (max_x - min_x),
        max_y - (cursor.y / height) * (max_y - min_y),
    ))
}

fn resized_axis(sign: i8, start_size: f32, pivot: f32, start_local: f32, cur_local: f32) -> f32 {
    if sign > 0 {
        let weight = 1.0 - pivot;
        if weight > 0.01 {
            cur_local / weight
        } else {
            start_size + (cur_local - start_local)
        }
    } else if pivot > 0.01 {
        -cur_local / pivot
    } else {
        start_size - (cur_local - start_local)
    }
}

const GUIDES_2D: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: PACKAGE,
    order: 55,
    create: || Box::<Guides2dExtension>::default(),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(GUIDES_2D);
}

#[cfg(test)]
#[path = "../tests/world_view/guides2d.rs"]
mod tests;

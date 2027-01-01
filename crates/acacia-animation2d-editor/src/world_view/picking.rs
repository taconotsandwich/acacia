//! Deformed-triangle 2D picking, bone/mesh/constraint/weight heatmap guides,
//! XY move-gizmo anchoring, and stroke-coalesced weight-brush / FFD viewport
//! pointer handling (`WorldViewExtension`, order 51).

use acacia_core::engine::ToGlam;
use std::collections::HashMap;

use acacia_animation2d::SkeletonRenderer;
use acacia_core::Entity;
use acacia_ecs::{IncludeInactive, World, WorldTransform2D};
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewExtensionProvider, WorldViewGesture, WorldViewGizmoAnchor,
    WorldViewGizmoPhase, WorldViewGuidePainter, WorldViewPickOrder, WorldViewPointer, WorldViewPointerOutcome,
    WorldViewPointerPhase, WorldViewSurface,
};
use glam::{Affine2, Vec2, Vec3};
use serde_json::json;

use crate::overlay_state::{
    SkeletonAuthoringTarget2D, SkeletonStrokeMode2D, SkeletonViewportOverlayState2D, SkeletonWeightStrokeSample2D,
};

pub const PACKAGE: &str = "acacia-animation2d";

const BONE_LINE_WIDTH_PX: f32 = 2.0;
const MESH_EDGE_WIDTH_PX: f32 = 1.0;
const JOINT_DISC_DIAMETER_PX: f32 = 7.0;
const SELECTED_RING_DIAMETER_PX: f32 = 12.0;
const SELECTED_RING_WIDTH_PX: f32 = 2.0;
const WEIGHT_DISC_DIAMETER_PX: f32 = 6.0;

#[derive(Clone, Debug)]
enum ActiveStroke2D {
    WeightBrush {
        node_id: String,
        skin_asset_id: String,
        slot: u16,
        attachment: String,
        bone_index: u16,
        samples: Vec<SkeletonWeightStrokeSample2D>,
    },
    FfdDrag {
        node_id: String,
        clip_asset_id: String,
        slot: u16,
        attachment: String,
        key_time: f32,
        vertex_index: u16,
        start_screen: Vec2,
        current_screen: Vec2,
        pixels_per_unit: f32,
    },
}

/// World View extension for 2D skeletal picking, guides, gizmo anchors, and
/// single-undo-per-stroke weight brush / FFD drags.
#[derive(Default)]
pub struct SkeletonPicking2D {
    overlay: SkeletonViewportOverlayState2D,
    gizmo_preview: Option<Vec3>,
    active_stroke: Option<ActiveStroke2D>,
}

impl SkeletonPicking2D {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(all(test, feature = "host"))]
    pub(crate) fn set_overlay_state(&mut self, overlay: SkeletonViewportOverlayState2D) {
        self.overlay = overlay;
    }

    pub fn overlay_state(&self) -> &SkeletonViewportOverlayState2D {
        &self.overlay
    }

    #[cfg(all(test, feature = "host"))]
    pub(crate) fn has_active_stroke(&self) -> bool {
        self.active_stroke.is_some()
    }

    fn screen_to_world_2d(context: &WorldViewContext<'_>, screen_px: [f32; 2]) -> Vec2 {
        let Some([min_x, min_y, max_x, max_y]) = context.projection.rect_2d() else {
            return Vec2::from_array(screen_px);
        };
        let w = (context.info.width.max(1)) as f32;
        let h = (context.info.height.max(1)) as f32;
        let u = screen_px[0] / w;
        let v = 1.0 - (screen_px[1] / h);
        Vec2::new(min_x + u * (max_x - min_x), min_y + v * (max_y - min_y))
    }
}

impl WorldViewExtension for SkeletonPicking2D {
    fn has_2d_surface(&self, world: &World) -> bool {
        let mut any = false;
        world.for_each_instance::<SkeletonRenderer>(IncludeInactive, |_, _| {
            any = true;
        });
        any
    }

    fn pick_2d(&self, context: &WorldViewContext<'_>, point: Vec2) -> Option<(WorldViewPickOrder, Entity)> {
        let (sort_key, entity) = acacia_animation2d::engine::pick_skeleton_2d_at(context.world, point, |entity| {
            context.entity_to_node.contains_key(&entity)
        })?;
        Some((WorldViewPickOrder::Painter(sort_key), entity))
    }

    fn sync_snapshot(
        &mut self,
        _world: &mut World,
        _entity_to_node: &HashMap<Entity, String>,
        snapshot: &EditorPanelSnapshot,
    ) {
        self.overlay = snapshot
            .extensions
            .get::<SkeletonViewportOverlayState2D>()
            .cloned()
            .unwrap_or_default();
    }

    fn gizmo_anchor(&self, context: &WorldViewContext<'_>) -> Option<WorldViewGizmoAnchor> {
        if context.info.surface != WorldViewSurface::Editor {
            return None;
        }
        if let Some(preview) = self.gizmo_preview {
            return Some(WorldViewGizmoAnchor {
                position: preview,
                locked: [false, false, true],
            });
        }
        let pos = match self.overlay.gizmo_target.as_ref()? {
            SkeletonAuthoringTarget2D::BoneSetup { world_pos, .. }
            | SkeletonAuthoringTarget2D::FfdVertex { world_pos, .. } => *world_pos,
        };
        Some(WorldViewGizmoAnchor {
            position: Vec3::new(pos.x, pos.y, 0.0),
            locked: [false, false, true],
        })
    }

    fn gizmo_moved(
        &mut self,
        context: &WorldViewContext<'_>,
        phase: WorldViewGizmoPhase,
        position: Vec3,
    ) -> WorldViewPointerOutcome {
        let Some(target) = self.overlay.gizmo_target.clone() else {
            self.gizmo_preview = None;
            return WorldViewPointerOutcome::Ignored;
        };
        match phase {
            WorldViewGizmoPhase::Drag => {
                // Preview only in memory during drag: zero undo steps per pointer move.
                self.gizmo_preview = Some(Vec3::new(position.x, position.y, 0.0));
                WorldViewPointerOutcome::Captured
            }
            WorldViewGizmoPhase::Cancel => {
                self.gizmo_preview = None;
                WorldViewPointerOutcome::Ignored
            }
            WorldViewGizmoPhase::Release => {
                self.gizmo_preview = None;
                let world_xy = Vec2::new(position.x, position.y);
                match target {
                    SkeletonAuthoringTarget2D::BoneSetup {
                        node_id,
                        skeleton_asset_id,
                        bone_index,
                        ..
                    } => {
                        let skel_xy = node_world_to_local_2d(context, &node_id, world_xy);
                        WorldViewPointerOutcome::Gesture(WorldViewGesture {
                            package: PACKAGE,
                            payload: json!({
                                "gesture": "set_bone_setup_position",
                                "skeleton_asset_id": skeleton_asset_id,
                                "bone_index": bone_index,
                                "skeleton_position": [skel_xy.x, skel_xy.y],
                            }),
                        })
                    }
                    SkeletonAuthoringTarget2D::FfdVertex {
                        node_id,
                        clip_asset_id,
                        slot,
                        attachment,
                        key_time,
                        vertex_index,
                        world_pos,
                    } => {
                        let delta = world_xy - world_pos;
                        let node_aff = active_node_world_affine_2d(context, explicit_node(&node_id));
                        WorldViewPointerOutcome::Gesture(WorldViewGesture {
                            package: PACKAGE,
                            payload: json!({
                                "gesture": "ffd_vertex_stroke",
                                "clip_asset_id": clip_asset_id,
                                "slot": slot,
                                "attachment": attachment,
                                "key_time": key_time,
                                "vertex_index": vertex_index,
                                "delta": [delta.x, delta.y],
                                "node_affine": node_aff.to_cols_array(),
                            }),
                        })
                    }
                }
            }
        }
    }

    fn pointer(&mut self, context: &WorldViewContext<'_>, pointer: WorldViewPointer) -> WorldViewPointerOutcome {
        if context.info.surface != WorldViewSurface::Editor {
            return WorldViewPointerOutcome::Ignored;
        }
        match pointer.phase {
            WorldViewPointerPhase::Press => {
                let Some(mode) = self.overlay.stroke_mode.clone() else {
                    return WorldViewPointerOutcome::Ignored;
                };
                match mode {
                    SkeletonStrokeMode2D::WeightBrush {
                        node_id,
                        skin_asset_id,
                        slot,
                        attachment,
                        bone_index,
                        radius,
                        strength,
                    } => {
                        let world_pt = Self::screen_to_world_2d(context, pointer.position);
                        self.active_stroke = Some(ActiveStroke2D::WeightBrush {
                            node_id,
                            skin_asset_id,
                            slot,
                            attachment,
                            bone_index,
                            samples: vec![SkeletonWeightStrokeSample2D {
                                position: world_pt,
                                radius,
                                strength,
                            }],
                        });
                        WorldViewPointerOutcome::Captured
                    }
                    SkeletonStrokeMode2D::FfdDrag {
                        node_id,
                        clip_asset_id,
                        slot,
                        attachment,
                        key_time,
                        vertex_index,
                        pixels_per_unit,
                    } => {
                        let screen = Vec2::from_array(pointer.position);
                        self.active_stroke = Some(ActiveStroke2D::FfdDrag {
                            node_id,
                            clip_asset_id,
                            slot,
                            attachment,
                            key_time,
                            vertex_index,
                            start_screen: screen,
                            current_screen: screen,
                            pixels_per_unit: pixels_per_unit.max(1e-3),
                        });
                        WorldViewPointerOutcome::Captured
                    }
                }
            }
            WorldViewPointerPhase::Drag => {
                let Some(stroke) = self.active_stroke.as_mut() else {
                    return WorldViewPointerOutcome::Ignored;
                };
                match stroke {
                    ActiveStroke2D::WeightBrush { samples, .. } => {
                        if let Some(last) = samples.last().copied() {
                            let world_pt = Self::screen_to_world_2d(context, pointer.position);
                            samples.push(SkeletonWeightStrokeSample2D {
                                position: world_pt,
                                radius: last.radius,
                                strength: last.strength,
                            });
                        }
                    }
                    ActiveStroke2D::FfdDrag { current_screen, .. } => {
                        *current_screen = Vec2::from_array(pointer.position);
                    }
                }
                // Never emit a gesture during pointer moves: keep accumulating the stroke.
                WorldViewPointerOutcome::Captured
            }
            WorldViewPointerPhase::Cancel => {
                self.active_stroke = None;
                WorldViewPointerOutcome::Ignored
            }
            WorldViewPointerPhase::Release => {
                let Some(stroke) = self.active_stroke.take() else {
                    return WorldViewPointerOutcome::Ignored;
                };
                match stroke {
                    ActiveStroke2D::WeightBrush {
                        node_id,
                        skin_asset_id,
                        slot,
                        attachment,
                        bone_index,
                        mut samples,
                    } => {
                        if let Some(last) = samples.last().copied() {
                            let release_pt = Self::screen_to_world_2d(context, pointer.position);
                            if (release_pt - last.position).length_squared() > 1e-8 {
                                samples.push(SkeletonWeightStrokeSample2D {
                                    position: release_pt,
                                    radius: last.radius,
                                    strength: last.strength,
                                });
                            }
                        }
                        let encoded_samples: Vec<serde_json::Value> = samples
                            .into_iter()
                            .map(|s| {
                                json!({
                                    "position": [s.position.x, s.position.y],
                                    "radius": s.radius,
                                    "strength": s.strength,
                                })
                            })
                            .collect();
                        let node_aff = active_node_world_affine_2d(context, explicit_node(&node_id));
                        WorldViewPointerOutcome::Gesture(WorldViewGesture {
                            package: PACKAGE,
                            payload: json!({
                                "gesture": "paint_weight_stroke",
                                "skin_asset_id": skin_asset_id,
                                "slot": slot,
                                "attachment": attachment,
                                "bone_index": bone_index,
                                "samples": encoded_samples,
                                "node_affine": node_aff.to_cols_array(),
                            }),
                        })
                    }
                    ActiveStroke2D::FfdDrag {
                        node_id,
                        clip_asset_id,
                        slot,
                        attachment,
                        key_time,
                        vertex_index,
                        start_screen,
                        pixels_per_unit,
                        ..
                    } => {
                        let end_screen = Vec2::from_array(pointer.position);
                        let delta = if context.projection.rect_2d().is_some() {
                            Self::screen_to_world_2d(context, pointer.position)
                                - Self::screen_to_world_2d(context, start_screen.to_array())
                        } else {
                            Vec2::new(
                                (end_screen.x - start_screen.x) / pixels_per_unit,
                                -(end_screen.y - start_screen.y) / pixels_per_unit,
                            )
                        };
                        let node_aff = active_node_world_affine_2d(context, explicit_node(&node_id));
                        WorldViewPointerOutcome::Gesture(WorldViewGesture {
                            package: PACKAGE,
                            payload: json!({
                                "gesture": "ffd_vertex_stroke",
                                "clip_asset_id": clip_asset_id,
                                "slot": slot,
                                "attachment": attachment,
                                "key_time": key_time,
                                "vertex_index": vertex_index,
                                "delta": [delta.x, delta.y],
                                "node_affine": node_aff.to_cols_array(),
                            }),
                        })
                    }
                }
            }
        }
    }

    fn draw_guides(&self, context: &WorldViewContext<'_>, painter: &mut dyn WorldViewGuidePainter) {
        if context.info.surface != WorldViewSurface::Editor
            || (self.overlay.node_id.is_empty() && context.selection.is_empty())
        {
            return;
        }
        let scale = context.info.scale_factor as f32;
        let palette = context.info.palette;
        let accent_c = palette.accent;
        let accent = [accent_c.red, accent_c.green, accent_c.blue, accent_c.alpha];
        let guide_c = palette.guide(true);
        let guide_color = [guide_c.red, guide_c.green, guide_c.blue, guide_c.alpha];
        let wire_color = [accent[0], accent[1], accent[2], 110];
        let screen = |pt: Vec2| context.projection.screen_point(Vec3::new(pt.x, pt.y, 0.0));

        for (&entity, node_id) in context.entity_to_node {
            let matches_target = if !self.overlay.node_id.is_empty() {
                node_id == &self.overlay.node_id
            } else {
                context.selection.contains(node_id)
            };
            if !matches_target {
                continue;
            }
            let Some(guides) = acacia_animation2d::engine::collect_skeleton_2d_guides(
                context.world,
                entity,
                self.overlay.selected_bone,
            ) else {
                continue;
            };

            if self.overlay.show_mesh_wireframe {
                for [a, b] in &guides.mesh_edges {
                    if let (Some(sa), Some(sb)) = (screen(*a), screen(*b)) {
                        painter.screen_line(sa, sb, MESH_EDGE_WIDTH_PX * scale, wire_color);
                    }
                }
            }

            for bone in &guides.bones {
                let is_sel = self.overlay.selected_bone == Some(bone.bone_index);
                let color = if is_sel { accent } else { guide_color };
                if let (Some(s0), Some(s1)) = (screen(bone.start), screen(bone.end)) {
                    painter.screen_line(s0, s1, BONE_LINE_WIDTH_PX * scale, color);
                }
                if let Some(s0) = screen(bone.start) {
                    painter.screen_disc(s0, JOINT_DISC_DIAMETER_PX * scale, color);
                    if is_sel {
                        painter.screen_ring(
                            s0,
                            SELECTED_RING_DIAMETER_PX * scale,
                            SELECTED_RING_WIDTH_PX * scale,
                            accent,
                        );
                    }
                }
            }

            for &(_, target_pt) in guides.ik_targets.iter().chain(guides.transform_targets.iter()) {
                if let Some(st) = screen(target_pt) {
                    painter.screen_ring(
                        st,
                        SELECTED_RING_DIAMETER_PX * scale,
                        SELECTED_RING_WIDTH_PX * scale,
                        accent,
                    );
                }
            }

            for &(v_pos, weight) in &guides.vertex_weights {
                if let Some(sv) = screen(v_pos) {
                    painter.screen_disc(sv, WEIGHT_DISC_DIAMETER_PX * scale, weight_heatmap_rgba(weight));
                }
            }
        }
    }
}

fn explicit_node(node_id: &str) -> Option<&str> {
    (!node_id.is_empty()).then_some(node_id)
}

fn active_node_world_affine_2d(context: &WorldViewContext<'_>, explicit_node_id: Option<&str>) -> Affine2 {
    let target = explicit_node_id
        .filter(|id| !id.is_empty())
        .or_else(|| context.selection.first().map(String::as_str));
    if let Some(target_id) = target {
        for (&entity, mapped_id) in context.entity_to_node {
            if mapped_id == target_id
                && let Some(wt) = context.world.get_component::<WorldTransform2D>(entity)
            {
                let aff = wt.to_matrix().to_glam();
                if aff.is_finite() && aff.matrix2.determinant().abs() > 1e-8 {
                    return aff;
                }
            }
        }
    }
    Affine2::IDENTITY
}

fn node_world_to_local_2d(context: &WorldViewContext<'_>, node_id: &str, world_xy: Vec2) -> Vec2 {
    let aff = active_node_world_affine_2d(context, Some(node_id));
    aff.inverse().transform_point2(world_xy)
}

fn rgba_u8(rgba: [f32; 4]) -> [u8; 4] {
    [
        (rgba[0].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba[1].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba[2].clamp(0.0, 1.0) * 255.0).round() as u8,
        (rgba[3].clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

fn weight_heatmap_rgba(weight: f32) -> [u8; 4] {
    let t = weight.clamp(0.0, 1.0);
    // Cold blue (0.0) -> green (0.5) -> hot red (1.0).
    let (r, g, b) = if t < 0.5 {
        let u = t * 2.0;
        (0.0, u, 1.0 - u)
    } else {
        let u = (t - 0.5) * 2.0;
        (u, 1.0 - u, 0.0)
    };
    rgba_u8([r, g, b, 0.92])
}

const SKELETON_PICKING_2D: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: PACKAGE,
    order: 51,
    create: || Box::new(SkeletonPicking2D::new()),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(SKELETON_PICKING_2D);
}

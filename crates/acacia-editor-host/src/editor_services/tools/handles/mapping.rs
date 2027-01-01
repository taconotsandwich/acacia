use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{GizmoTool, NodePose3D, TransformSpace, Vector3};
use acacia_editor_protocol::viewport::{ToolHandle, ToolHandleKind, ToolHandleValue};
use acacia_gizmos::handles::{
    AxisSliderDrag, Bounds2DDrag, Bounds3DDrag, FreeMove2DDrag, FreeMove3DDrag, Radius2DDrag, Radius3DDrag,
    RotationDiscDrag, TransformDrag, hit_test_axis_slider, hit_test_bounds_2d, hit_test_bounds_3d, hit_test_button_2d,
    hit_test_button_3d, hit_test_free_move_2d, hit_test_free_move_3d, hit_test_position, hit_test_radius_2d,
    hit_test_radius_3d, hit_test_rotation, hit_test_rotation_disc, hit_test_scale,
};
use acacia_gizmos::{GizmoCameraView, GizmoSnapSpec, TransformGizmoPart};
use glam::{Quat, Vec2, Vec3};

use super::{ActiveDragKind, ActiveHandleDrag, HandleHit, HoveredHandle};

pub(super) fn hit_to_hovered(id: u64, hit: HandleHit) -> HoveredHandle {
    match hit {
        HandleHit::Single => HoveredHandle {
            id,
            part: TransformGizmoPart::None,
            face: None,
        },
        HandleHit::Transform(part) => HoveredHandle { id, part, face: None },
        HandleHit::BoundsFace(face) => HoveredHandle {
            id,
            part: TransformGizmoPart::None,
            face: Some(face),
        },
    }
}

pub(super) fn hit_test_handles(
    handles: &[ToolHandle],
    camera: &GizmoCameraView,
    cursor: Vec2,
) -> Option<(usize, HandleHit)> {
    let view_is_2d = camera.orthographic;
    let mut best: Option<(usize, HandleHit, f32, f32)> = None;
    for (index, handle) in handles.iter().enumerate() {
        if handle.is_2d() != view_is_2d {
            continue;
        }
        let hit = match handle.spec {
            ToolHandleKind::Position { position, rotation } => {
                hit_test_position(Vec3::from_array(position), Quat::from_array(rotation), camera, cursor)
                    .map(HandleHit::Transform)
            }
            ToolHandleKind::Rotation { position, rotation } => {
                hit_test_rotation(Vec3::from_array(position), Quat::from_array(rotation), camera, cursor)
                    .map(HandleHit::Transform)
            }
            ToolHandleKind::Scale { position, rotation, .. } => {
                hit_test_scale(Vec3::from_array(position), Quat::from_array(rotation), camera, cursor)
                    .map(HandleHit::Transform)
            }
            ToolHandleKind::AxisSlider {
                position, direction, ..
            } => hit_test_axis_slider(Vec3::from_array(position), Vec3::from_array(direction), camera, cursor)
                .then_some(HandleHit::Single),
            ToolHandleKind::FreeMove2D { position, size_px, .. } => {
                hit_test_free_move_2d(Vec2::from_array(position), size_px, camera, cursor).then_some(HandleHit::Single)
            }
            ToolHandleKind::FreeMove3D { position, size_px, .. } => {
                hit_test_free_move_3d(Vec3::from_array(position), size_px, camera, cursor).then_some(HandleHit::Single)
            }
            ToolHandleKind::Radius2D { center, radius, .. } => {
                hit_test_radius_2d(Vec2::from_array(center), radius, camera, cursor).then_some(HandleHit::Single)
            }
            ToolHandleKind::Radius3D {
                center, radius, axis, ..
            } => hit_test_radius_3d(Vec3::from_array(center), radius, Vec3::from_array(axis), camera, cursor)
                .then_some(HandleHit::Single),
            ToolHandleKind::RotationDisc { center, axis, .. } => {
                hit_test_rotation_disc(Vec3::from_array(center), Vec3::from_array(axis), camera, cursor)
                    .then_some(HandleHit::Single)
            }
            ToolHandleKind::Bounds2D { min, max, .. } => hit_test_bounds_2d(
                acacia_core::engine::rect_between(Vec2::from_array(min), Vec2::from_array(max)),
                camera,
                cursor,
            )
            .map(HandleHit::BoundsFace),
            ToolHandleKind::Bounds3D { min, max, .. } => hit_test_bounds_3d(
                acacia_core::engine::aabb3d(Vec3::from_array(min), Vec3::from_array(max)),
                camera,
                cursor,
            )
            .map(HandleHit::BoundsFace),
            ToolHandleKind::Button2D { position, size_px, .. } => {
                hit_test_button_2d(Vec2::from_array(position), size_px, camera, cursor).then_some(HandleHit::Single)
            }
            ToolHandleKind::Button3D { position, size_px, .. } => {
                hit_test_button_3d(Vec3::from_array(position), size_px, camera, cursor).then_some(HandleHit::Single)
            }
        };
        if let Some(hit) = hit {
            let (primary, anchor) = handle_hit_priority(&handle.spec, hit, camera, cursor);
            let better = match best {
                None => true,
                Some((_, _, best_primary, best_anchor)) => {
                    primary < best_primary - 1e-3
                        || ((primary - best_primary).abs() <= 1e-3 && anchor < best_anchor - 1e-3)
                }
            };
            if better {
                best = Some((index, hit, primary, anchor));
            }
        }
    }
    best.map(|(index, hit, _, _)| (index, hit))
}

fn handle_hit_priority(spec: &ToolHandleKind, hit: HandleHit, camera: &GizmoCameraView, cursor: Vec2) -> (f32, f32) {
    let screen_dist = |world: Vec3| {
        camera
            .world_to_screen(world)
            .map_or(f32::INFINITY, |pt| pt.distance(cursor))
    };
    match *spec {
        ToolHandleKind::FreeMove2D { position, .. } | ToolHandleKind::Button2D { position, .. } => {
            let d = screen_dist(Vec2::from_array(position).extend(0.0));
            (d, d)
        }
        ToolHandleKind::FreeMove3D { position, .. }
        | ToolHandleKind::Button3D { position, .. }
        | ToolHandleKind::Position { position, .. }
        | ToolHandleKind::Rotation { position, .. }
        | ToolHandleKind::Scale { position, .. } => {
            let d = screen_dist(Vec3::from_array(position));
            (d, d)
        }
        ToolHandleKind::AxisSlider {
            position, direction, ..
        } => {
            let start = Vec3::from_array(position);
            let axis = Vec3::from_array(direction).try_normalize().unwrap_or(Vec3::Y);
            let tip = start + axis * camera.dp_scale_at(start, 72.0);
            let anchor = screen_dist(start);
            let seg = match (camera.world_to_screen(start), camera.world_to_screen(tip)) {
                (Some(a), Some(b)) => {
                    let ab = b - a;
                    let len_sq = ab.length_squared();
                    let t = if len_sq <= 1e-6 {
                        0.0
                    } else {
                        ((cursor - a).dot(ab) / len_sq).clamp(0.0, 1.0)
                    };
                    cursor.distance(a + ab * t)
                }
                _ => anchor,
            };
            (seg, anchor)
        }
        ToolHandleKind::Radius2D { center, radius, .. } => {
            let knob = Vec2::from_array(center) + Vec2::X * radius.max(0.01);
            let d = screen_dist(knob.extend(0.0));
            (d, d)
        }
        ToolHandleKind::Radius3D {
            center, radius, axis, ..
        } => {
            let dir = Vec3::from_array(axis).try_normalize().unwrap_or(Vec3::X);
            let d = screen_dist(Vec3::from_array(center) + dir * radius.max(0.01));
            (d, d)
        }
        ToolHandleKind::RotationDisc { center, .. } => {
            let d = screen_dist(Vec3::from_array(center));
            (0.0, d)
        }
        ToolHandleKind::Bounds2D { min, max, .. } => {
            let rect = acacia_core::engine::rect_between(Vec2::from_array(min), Vec2::from_array(max));
            let c = rect.center();
            let pt = match hit {
                HandleHit::BoundsFace(0) => Vec2::new(min[0], c.y),
                HandleHit::BoundsFace(1) => Vec2::new(max[0], c.y),
                HandleHit::BoundsFace(2) => Vec2::new(c.x, min[1]),
                _ => Vec2::new(c.x, max[1]),
            };
            let d = screen_dist(pt.extend(0.0));
            (d, d)
        }
        ToolHandleKind::Bounds3D { min, max, .. } => {
            let aabb = acacia_core::engine::aabb3d(Vec3::from_array(min), Vec3::from_array(max));
            let c = aabb.center();
            let pt = match hit {
                HandleHit::BoundsFace(0) => Vec3::new(min[0], c.y, c.z),
                HandleHit::BoundsFace(1) => Vec3::new(max[0], c.y, c.z),
                HandleHit::BoundsFace(2) => Vec3::new(c.x, min[1], c.z),
                HandleHit::BoundsFace(3) => Vec3::new(c.x, max[1], c.z),
                HandleHit::BoundsFace(4) => Vec3::new(c.x, c.y, min[2]),
                _ => Vec3::new(c.x, c.y, max[2]),
            };
            let d = screen_dist(pt);
            (d, d)
        }
    }
}

pub(super) fn begin_drag(
    tool_id: &str,
    handle: &ToolHandle,
    hit: HandleHit,
    camera: &GizmoCameraView,
    snap: GizmoSnapSpec,
    cursor: Vec2,
) -> Option<ActiveHandleDrag> {
    let (start_value, drag, part, face, start_pose) = match (handle.spec.clone(), hit) {
        (ToolHandleKind::Position { position, rotation }, HandleHit::Transform(part)) => {
            let pose = NodePose3D::new(
                Vector3::from_array(position),
                Quat::from_array(rotation).normalize().to_script(),
                Vector3::ONE,
            );
            let drag = TransformDrag::begin(
                GizmoTool::Move,
                part,
                TransformSpace::Local,
                snap,
                false,
                cursor,
                pose,
                pose.position.to_glam(),
                camera,
            )?;
            (
                ToolHandleValue::Position3D { value: position },
                ActiveDragKind::Position(drag),
                part,
                None,
                Some(pose),
            )
        }
        (ToolHandleKind::Rotation { position, rotation }, HandleHit::Transform(part)) => {
            let rot = Quat::from_array(rotation).normalize();
            let pose = NodePose3D::new(Vector3::from_array(position), rot.to_script(), Vector3::ONE);
            let drag = TransformDrag::begin(
                GizmoTool::Rotate,
                part,
                TransformSpace::Local,
                snap,
                false,
                cursor,
                pose,
                pose.position.to_glam(),
                camera,
            )?;
            (
                ToolHandleValue::Rotation { value: rot.to_array() },
                ActiveDragKind::Rotation(drag),
                part,
                None,
                Some(pose),
            )
        }
        (
            ToolHandleKind::Scale {
                position,
                rotation,
                scale,
            },
            HandleHit::Transform(part),
        ) => {
            let pose = NodePose3D::new(
                Vector3::from_array(position),
                Quat::from_array(rotation).normalize().to_script(),
                Vector3::from_array(scale),
            );
            let drag = TransformDrag::begin(
                GizmoTool::Scale,
                part,
                TransformSpace::Local,
                snap,
                false,
                cursor,
                pose,
                pose.position.to_glam(),
                camera,
            )?;
            (
                ToolHandleValue::Scale { value: scale },
                ActiveDragKind::Scale(drag),
                part,
                None,
                Some(pose),
            )
        }
        (
            ToolHandleKind::AxisSlider {
                position, direction, ..
            },
            _,
        ) => (
            ToolHandleValue::Position3D { value: position },
            ActiveDragKind::AxisSlider(AxisSliderDrag::begin(
                Vec3::from_array(position),
                Vec3::from_array(direction),
                cursor,
                camera,
            )),
            TransformGizmoPart::None,
            None,
            None,
        ),
        (ToolHandleKind::FreeMove2D { position, .. }, _) => (
            ToolHandleValue::Position2D { value: position },
            ActiveDragKind::FreeMove2D(FreeMove2DDrag::begin(Vec2::from_array(position), cursor, camera)?),
            TransformGizmoPart::None,
            None,
            None,
        ),
        (ToolHandleKind::FreeMove3D { position, .. }, _) => (
            ToolHandleValue::Position3D { value: position },
            ActiveDragKind::FreeMove3D(FreeMove3DDrag::begin(Vec3::from_array(position), cursor, camera)?),
            TransformGizmoPart::None,
            None,
            None,
        ),
        (ToolHandleKind::Radius2D { center, radius, .. }, _) => (
            ToolHandleValue::Scalar { value: radius },
            ActiveDragKind::Radius2D(Radius2DDrag::begin(Vec2::from_array(center), radius, cursor, camera)?),
            TransformGizmoPart::None,
            None,
            None,
        ),
        (
            ToolHandleKind::Radius3D {
                center, radius, axis, ..
            },
            _,
        ) => (
            ToolHandleValue::Scalar { value: radius },
            ActiveDragKind::Radius3D(Radius3DDrag::begin(
                Vec3::from_array(center),
                radius,
                Vec3::from_array(axis),
                cursor,
                camera,
            )),
            TransformGizmoPart::None,
            None,
            None,
        ),
        (
            ToolHandleKind::RotationDisc {
                center, axis, rotation, ..
            },
            _,
        ) => {
            let rot = Quat::from_array(rotation).normalize();
            (
                ToolHandleValue::Rotation { value: rot.to_array() },
                ActiveDragKind::RotationDisc(RotationDiscDrag::begin(
                    Vec3::from_array(center),
                    Vec3::from_array(axis),
                    rot,
                    cursor,
                    camera,
                )?),
                TransformGizmoPart::None,
                None,
                None,
            )
        }
        (ToolHandleKind::Bounds2D { min, max, .. }, HandleHit::BoundsFace(edge)) => {
            let rect = acacia_core::engine::rect_between(Vec2::from_array(min), Vec2::from_array(max));
            (
                ToolHandleValue::Bounds2D { min, max },
                ActiveDragKind::Bounds2D(Bounds2DDrag::begin(rect, edge, cursor, camera)?),
                TransformGizmoPart::None,
                Some(edge),
                None,
            )
        }
        (ToolHandleKind::Bounds3D { min, max, .. }, HandleHit::BoundsFace(face)) => {
            let bounds = acacia_core::engine::aabb3d(Vec3::from_array(min), Vec3::from_array(max));
            (
                ToolHandleValue::Bounds3D { min, max },
                ActiveDragKind::Bounds3D(Bounds3DDrag::begin(bounds, face, cursor, camera)),
                TransformGizmoPart::None,
                Some(face),
                None,
            )
        }
        (ToolHandleKind::Button2D { position, size_px, .. }, _) => (
            ToolHandleValue::Button,
            ActiveDragKind::Button2D {
                position: Vec2::from_array(position),
                size_px,
            },
            TransformGizmoPart::None,
            None,
            None,
        ),
        (ToolHandleKind::Button3D { position, size_px, .. }, _) => (
            ToolHandleValue::Button,
            ActiveDragKind::Button3D {
                position: Vec3::from_array(position),
                size_px,
            },
            TransformGizmoPart::None,
            None,
            None,
        ),
        _ => return None,
    };
    Some(ActiveHandleDrag {
        tool_id: tool_id.to_owned(),
        id: handle.id,
        is_2d: handle.is_2d(),
        kind_discriminant: handle_kind_tag(&handle.spec),
        snap: handle.snap,
        start_value,
        last_value: start_value,
        drag,
        part,
        face,
        start_pose,
        delta_angle: 0.0,
        scope: None,
    })
}

pub(super) fn evaluate_drag(
    active: &mut ActiveHandleDrag,
    camera: &GizmoCameraView,
    snap: GizmoSnapSpec,
    pixel_grid_snap_2d: bool,
    cursor: Vec2,
) -> Option<ToolHandleValue> {
    match active.drag {
        ActiveDragKind::Position(drag) => {
            let (pose, _) = drag.evaluate(cursor, camera)?;
            Some(ToolHandleValue::Position3D {
                value: pose.position.to_array(),
            })
        }
        ActiveDragKind::Rotation(drag) => {
            let (pose, angle) = drag.evaluate(cursor, camera)?;
            active.delta_angle = angle;
            Some(ToolHandleValue::Rotation {
                value: pose.rotation.to_array(),
            })
        }
        ActiveDragKind::Scale(drag) => {
            let (pose, _) = drag.evaluate(cursor, camera)?;
            Some(ToolHandleValue::Scale {
                value: pose.scale.to_array(),
            })
        }
        ActiveDragKind::AxisSlider(drag) => Some(ToolHandleValue::Position3D {
            value: drag.evaluate(cursor, camera, snap).to_array(),
        }),
        ActiveDragKind::FreeMove2D(drag) => Some(ToolHandleValue::Position2D {
            value: drag.evaluate(cursor, camera, snap, pixel_grid_snap_2d)?.to_array(),
        }),
        ActiveDragKind::FreeMove3D(drag) => Some(ToolHandleValue::Position3D {
            value: drag.evaluate(cursor, camera, snap)?.to_array(),
        }),
        ActiveDragKind::Radius2D(drag) => Some(ToolHandleValue::Scalar {
            value: drag.evaluate(cursor, camera, snap)?,
        }),
        ActiveDragKind::Radius3D(drag) => Some(ToolHandleValue::Scalar {
            value: drag.evaluate(cursor, camera, snap),
        }),
        ActiveDragKind::RotationDisc(drag) => {
            let (rot, angle) = drag.evaluate(cursor, camera, snap)?;
            active.delta_angle = angle;
            Some(ToolHandleValue::Rotation { value: rot.to_array() })
        }
        ActiveDragKind::Bounds2D(drag) => {
            let rect = drag.evaluate(cursor, camera, snap, pixel_grid_snap_2d)?;
            Some(ToolHandleValue::Bounds2D {
                min: rect.min().to_array(),
                max: rect.max().to_array(),
            })
        }
        ActiveDragKind::Bounds3D(drag) => {
            let bounds = drag.evaluate(cursor, camera, snap);
            Some(ToolHandleValue::Bounds3D {
                min: bounds.min().to_array(),
                max: bounds.max().to_array(),
            })
        }
        ActiveDragKind::Button2D { .. } | ActiveDragKind::Button3D { .. } => None,
    }
}

pub(super) fn handle_kind_tag(kind: &ToolHandleKind) -> u8 {
    match kind {
        ToolHandleKind::Position { .. } => 0,
        ToolHandleKind::Rotation { .. } => 1,
        ToolHandleKind::Scale { .. } => 2,
        ToolHandleKind::AxisSlider { .. } => 3,
        ToolHandleKind::FreeMove2D { .. } => 4,
        ToolHandleKind::FreeMove3D { .. } => 5,
        ToolHandleKind::Radius2D { .. } => 6,
        ToolHandleKind::Radius3D { .. } => 7,
        ToolHandleKind::RotationDisc { .. } => 8,
        ToolHandleKind::Bounds2D { .. } => 9,
        ToolHandleKind::Bounds3D { .. } => 10,
        ToolHandleKind::Button2D { .. } => 11,
        ToolHandleKind::Button3D { .. } => 12,
    }
}

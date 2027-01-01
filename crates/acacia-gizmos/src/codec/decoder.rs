use acacia_app::RenderLayerMask;
use acacia_core::engine::{ToScript, asset_id_from_bytes, script_slice, texture_ref_from_wire};
use acacia_core::{Color, NodePose2D, NodePose3D, Plane, TextureRef, Vector2, Vector3};
use glam::{Mat4, Quat, Vec2, Vec3};

use super::{
    GIZMO_STREAM_MAGIC, GIZMO_STREAM_VERSION, GizmoCodecError, GizmoCommandDecoder, GizmoOpcode, MAX_COMMAND_ELEMENTS,
    MAX_STACK_DEPTH,
};
use crate::gizmos2d::Gizmos2D;
use crate::gizmos3d::Gizmos3D;
use crate::recorder::GizmoRecorder;
use crate::retained::{RetainedGizmo2D, RetainedGizmo3D};
use crate::stream::GizmoPrimitiveBatch;
use crate::style::{GizmoCap, GizmoGroup, GizmoLineJoin, GizmoLineStyle, GizmoMarkerShape, GizmoStyle};

impl<'a> GizmoCommandDecoder<'a> {
    /// Parse header and decode commands into [`Gizmos2D`].
    pub fn decode_2d(bytes: &'a [u8], gizmos: &mut Gizmos2D) -> Result<(), GizmoCodecError> {
        let mut reader = Self { bytes, offset: 0 };
        let is_2d = reader.read_header()?;
        if !is_2d {
            return Err(GizmoCodecError::DimensionMismatch {
                expected_2d: true,
                actual_2d: false,
            });
        }
        reader.decode_2d_body(gizmos)
    }

    /// Parse header and decode commands into [`Gizmos3D`].
    pub fn decode_3d(bytes: &'a [u8], gizmos: &mut Gizmos3D) -> Result<(), GizmoCodecError> {
        let mut reader = Self { bytes, offset: 0 };
        let is_2d = reader.read_header()?;
        if is_2d {
            return Err(GizmoCodecError::DimensionMismatch {
                expected_2d: false,
                actual_2d: true,
            });
        }
        reader.decode_3d_body(gizmos)
    }

    fn read_header(&mut self) -> Result<bool, GizmoCodecError> {
        if self.bytes.len() < 8 {
            return Err(GizmoCodecError::TruncatedHeader);
        }
        let magic: [u8; 4] = self.bytes[0..4].try_into().expect("4 bytes");
        if magic != GIZMO_STREAM_MAGIC {
            return Err(GizmoCodecError::InvalidMagic(magic));
        }
        let version = u16::from_le_bytes([self.bytes[4], self.bytes[5]]);
        if version != GIZMO_STREAM_VERSION {
            return Err(GizmoCodecError::UnsupportedVersion(version));
        }
        let flags = u16::from_le_bytes([self.bytes[6], self.bytes[7]]);
        self.offset = 8;
        Ok((flags & 1) != 0)
    }

    /// Parse header and decode commands into a [`RetainedGizmo2D`].
    pub fn decode_retained_2d(bytes: &'a [u8]) -> Result<RetainedGizmo2D, GizmoCodecError> {
        let mut reader = Self { bytes, offset: 0 };
        if !reader.read_header()? {
            return Err(GizmoCodecError::DimensionMismatch {
                expected_2d: true,
                actual_2d: false,
            });
        }
        reader.decode_2d_recording(true).map(RetainedGizmo2D::from_batch)
    }

    /// Decode the commands of a retained gizmo into one batch.
    fn decode_2d_recording(&mut self, draws: bool) -> Result<GizmoPrimitiveBatch, GizmoCodecError> {
        let mut recording = Gizmos2D {
            recorder: GizmoRecorder::retaining(true, draws),
        };
        self.decode_2d_body(&mut recording)?;
        Ok(recording.recorder.retained.unwrap_or_default())
    }

    fn decode_2d_body(&mut self, gizmos: &mut Gizmos2D) -> Result<(), GizmoCodecError> {
        let mut style_depth = 0usize;
        let mut matrix_depth = 0usize;
        while self.offset < self.bytes.len() {
            let raw_op = self.read_u8()?;
            let op = GizmoOpcode::from_u8(raw_op).ok_or(GizmoCodecError::UnknownOpcode(raw_op))?;
            if self.try_handle_stack_op(op, &mut gizmos.recorder, &mut style_depth, &mut matrix_depth)? {
                continue;
            }
            if op == GizmoOpcode::Stamp {
                if gizmos.recorder.retained.is_some() {
                    return Err(GizmoCodecError::NestedStamp);
                }
                let pose = self.read_matrix()?;
                let len = self.read_u32()? as usize;
                let bytes = self.read_bytes(len)?;
                let recorded = Self { bytes, offset: 0 }.decode_2d_recording(gizmos.recorder.draws)?;
                gizmos.recorder.stamp(pose, &recorded);
                continue;
            }
            self.decode_2d_op(op, gizmos)?;
        }
        Self::finish_stacks(&mut gizmos.recorder, style_depth, matrix_depth)
    }

    fn decode_2d_op(&mut self, op: GizmoOpcode, gizmos: &mut Gizmos2D) -> Result<(), GizmoCodecError> {
        if self.decode_2d_curve_or_arc(op, gizmos)? || self.decode_2d_shape_or_helper(op, gizmos)? {
            return Ok(());
        }
        Err(GizmoCodecError::DimensionMismatch {
            expected_2d: true,
            actual_2d: false,
        })
    }

    fn decode_2d_curve_or_arc(&mut self, op: GizmoOpcode, gizmos: &mut Gizmos2D) -> Result<bool, GizmoCodecError> {
        match op {
            GizmoOpcode::Line2D => {
                let (a, b, c) = (self.read_vec2()?, self.read_vec2()?, self.read_color()?);
                gizmos.line(a.to_script(), b.to_script(), c);
            }
            GizmoOpcode::Ray2D => {
                let (o, d, c) = (self.read_vec2()?, self.read_vec2()?, self.read_color()?);
                gizmos.ray(o.to_script(), d.to_script(), c);
            }
            GizmoOpcode::Polyline2D => {
                let closed = self.read_u8()? != 0;
                let pts = self.read_vec2_list()?;
                let c = self.read_color()?;
                gizmos.polyline(script_slice(&pts), closed, c);
            }
            GizmoOpcode::Circle2D | GizmoOpcode::CircleFilled2D => {
                let (center, r, c) = (self.read_vec2()?, self.read_f32()?, self.read_color()?);
                if op == GizmoOpcode::CircleFilled2D {
                    gizmos.circle_filled(center.to_script(), r, c);
                } else {
                    gizmos.circle(center.to_script(), r, c);
                }
            }
            GizmoOpcode::Arc2D | GizmoOpcode::Sector2D => {
                let (center, r, start, sweep) =
                    (self.read_vec2()?, self.read_f32()?, self.read_f32()?, self.read_f32()?);
                let c = self.read_color()?;
                if op == GizmoOpcode::Sector2D {
                    gizmos.sector(center.to_script(), r, start, sweep, c);
                } else {
                    gizmos.arc(center.to_script(), r, start, sweep, c);
                }
            }
            GizmoOpcode::Annulus2D => {
                let center = self.read_vec2()?;
                let (r0, r1, start, sweep) = (self.read_f32()?, self.read_f32()?, self.read_f32()?, self.read_f32()?);
                let c = self.read_color()?;
                gizmos.annulus(center.to_script(), r0, r1, start, sweep, c);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn decode_2d_shape_or_helper(&mut self, op: GizmoOpcode, gizmos: &mut Gizmos2D) -> Result<bool, GizmoCodecError> {
        match op {
            GizmoOpcode::Rect2D | GizmoOpcode::RectFilled2D => {
                let (center, size, angle, c) = (
                    self.read_vec2()?,
                    self.read_vec2()?,
                    self.read_f32()?,
                    self.read_color()?,
                );
                if op == GizmoOpcode::RectFilled2D {
                    gizmos.rect_filled(center.to_script(), size.to_script(), angle, c);
                } else {
                    gizmos.rect(center.to_script(), size.to_script(), angle, c);
                }
            }
            GizmoOpcode::Capsule2D => {
                let (center, r, hh, angle, c) = (
                    self.read_vec2()?,
                    self.read_f32()?,
                    self.read_f32()?,
                    self.read_f32()?,
                    self.read_color()?,
                );
                gizmos.capsule(center.to_script(), r, hh, angle, c);
            }
            GizmoOpcode::Polygon2D => {
                let pts = self.read_vec2_list()?;
                let filled = self.read_u8()? != 0;
                let c = self.read_color()?;
                if filled {
                    gizmos.polygon_filled(script_slice(&pts), c);
                } else {
                    gizmos.polygon(script_slice(&pts), c);
                }
            }
            GizmoOpcode::Arrow2D => {
                let (a, b, head, c) = (
                    self.read_vec2()?,
                    self.read_vec2()?,
                    self.read_f32()?,
                    self.read_color()?,
                );
                gizmos.arrow(a.to_script(), b.to_script(), head, c);
            }
            GizmoOpcode::Cross2D => {
                let (center, size, c) = (self.read_vec2()?, self.read_f32()?, self.read_color()?);
                gizmos.cross(center.to_script(), size, c);
            }
            GizmoOpcode::Marker2D => {
                let (pos, size_px, tag, c) = (self.read_vec2()?, self.read_f32()?, self.read_u8()?, self.read_color()?);
                let shape =
                    GizmoMarkerShape::from_u8(tag).ok_or(GizmoCodecError::InvalidEnumTag("marker_shape", tag))?;
                gizmos.marker(pos.to_script(), size_px, shape, c);
            }
            GizmoOpcode::Grid2D => {
                let (center, cell_size) = (self.read_vec2()?, self.read_vec2()?);
                let cells = [self.read_u32()?, self.read_u32()?];
                let c = self.read_color()?;
                gizmos.grid(center.to_script(), cell_size.to_script(), cells[0], cells[1], c);
            }
            GizmoOpcode::Bezier2D => {
                let (p0, p1, p2, p3) = (
                    self.read_vec2()?,
                    self.read_vec2()?,
                    self.read_vec2()?,
                    self.read_vec2()?,
                );
                let (segs, c) = (self.read_u32()?, self.read_color()?);
                gizmos.bezier(p0.to_script(), p1.to_script(), p2.to_script(), p3.to_script(), segs, c);
            }
            GizmoOpcode::Axes2D => {
                let (origin, rot, size) = (self.read_vec2()?, self.read_f32()?, self.read_f32()?);
                gizmos.axes(NodePose2D::new(origin.to_script(), rot, Vector2::ONE), size);
            }
            GizmoOpcode::Triangle2D => {
                let (a, b, c, color) = (
                    self.read_vec2()?,
                    self.read_vec2()?,
                    self.read_vec2()?,
                    self.read_color()?,
                );
                gizmos.triangle(a.to_script(), b.to_script(), c.to_script(), color);
            }
            GizmoOpcode::Icon => {
                let (pos, texture, size_px, tint) = (
                    self.read_vec3()?,
                    self.read_texture()?,
                    self.read_f32()?,
                    self.read_color()?,
                );
                gizmos.icon(pos.truncate().to_script(), texture, size_px, tint);
            }
            GizmoOpcode::Label => {
                let (pos, font, c, text) = self.read_label()?;
                gizmos.label(pos.truncate().to_script(), text, c, font);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Parse header and decode commands into a [`RetainedGizmo3D`].
    pub fn decode_retained_3d(bytes: &'a [u8]) -> Result<RetainedGizmo3D, GizmoCodecError> {
        let mut reader = Self { bytes, offset: 0 };
        if reader.read_header()? {
            return Err(GizmoCodecError::DimensionMismatch {
                expected_2d: false,
                actual_2d: true,
            });
        }
        reader.decode_3d_recording(true).map(RetainedGizmo3D::from_batch)
    }

    /// Decode the commands of a retained gizmo into one batch.
    fn decode_3d_recording(&mut self, draws: bool) -> Result<GizmoPrimitiveBatch, GizmoCodecError> {
        let mut recording = Gizmos3D {
            recorder: GizmoRecorder::retaining(false, draws),
        };
        self.decode_3d_body(&mut recording)?;
        Ok(recording.recorder.retained.unwrap_or_default())
    }

    fn decode_3d_body(&mut self, gizmos: &mut Gizmos3D) -> Result<(), GizmoCodecError> {
        let mut style_depth = 0usize;
        let mut matrix_depth = 0usize;
        while self.offset < self.bytes.len() {
            let raw_op = self.read_u8()?;
            let op = GizmoOpcode::from_u8(raw_op).ok_or(GizmoCodecError::UnknownOpcode(raw_op))?;
            if self.try_handle_stack_op(op, &mut gizmos.recorder, &mut style_depth, &mut matrix_depth)? {
                continue;
            }
            if op == GizmoOpcode::Stamp {
                if gizmos.recorder.retained.is_some() {
                    return Err(GizmoCodecError::NestedStamp);
                }
                let pose = self.read_matrix()?;
                let len = self.read_u32()? as usize;
                let bytes = self.read_bytes(len)?;
                let recorded = Self { bytes, offset: 0 }.decode_3d_recording(gizmos.recorder.draws)?;
                gizmos.recorder.stamp(pose, &recorded);
                continue;
            }
            self.decode_3d_op(op, gizmos)?;
        }
        Self::finish_stacks(&mut gizmos.recorder, style_depth, matrix_depth)
    }

    fn decode_3d_op(&mut self, op: GizmoOpcode, gizmos: &mut Gizmos3D) -> Result<(), GizmoCodecError> {
        if self.decode_3d_curve_or_arc(op, gizmos)?
            || self.decode_3d_volume(op, gizmos)?
            || self.decode_3d_helper(op, gizmos)?
        {
            return Ok(());
        }
        Err(GizmoCodecError::DimensionMismatch {
            expected_2d: false,
            actual_2d: true,
        })
    }

    fn decode_3d_curve_or_arc(&mut self, op: GizmoOpcode, gizmos: &mut Gizmos3D) -> Result<bool, GizmoCodecError> {
        match op {
            GizmoOpcode::Line3D => {
                let (a, b, c) = (self.read_vec3()?, self.read_vec3()?, self.read_color()?);
                gizmos.line(a.to_script(), b.to_script(), c);
            }
            GizmoOpcode::Ray3D => {
                let (o, d, c) = (self.read_vec3()?, self.read_vec3()?, self.read_color()?);
                gizmos.ray(o.to_script(), d.to_script(), c);
            }
            GizmoOpcode::Polyline3D => {
                let closed = self.read_u8()? != 0;
                let pts = self.read_vec3_list()?;
                let c = self.read_color()?;
                gizmos.polyline(script_slice(&pts), closed, c);
            }
            GizmoOpcode::Circle3D | GizmoOpcode::CircleFilled3D => {
                let (center, normal, r, c) = (
                    self.read_vec3()?,
                    self.read_vec3()?,
                    self.read_f32()?,
                    self.read_color()?,
                );
                if op == GizmoOpcode::CircleFilled3D {
                    gizmos.circle_filled(center.to_script(), normal.to_script(), r, c);
                } else {
                    gizmos.circle(center.to_script(), normal.to_script(), r, c);
                }
            }
            GizmoOpcode::Arc3D | GizmoOpcode::Sector3D => {
                let (center, normal, dir, r, sweep, c) = (
                    self.read_vec3()?,
                    self.read_vec3()?,
                    self.read_vec3()?,
                    self.read_f32()?,
                    self.read_f32()?,
                    self.read_color()?,
                );
                if op == GizmoOpcode::Sector3D {
                    gizmos.sector(center.to_script(), normal.to_script(), dir.to_script(), r, sweep, c);
                } else {
                    gizmos.arc(center.to_script(), normal.to_script(), dir.to_script(), r, sweep, c);
                }
            }
            GizmoOpcode::Bezier3D => {
                let (p0, p1, p2, p3) = (
                    self.read_vec3()?,
                    self.read_vec3()?,
                    self.read_vec3()?,
                    self.read_vec3()?,
                );
                let (segs, c) = (self.read_u32()?, self.read_color()?);
                gizmos.bezier(p0.to_script(), p1.to_script(), p2.to_script(), p3.to_script(), segs, c);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn decode_3d_volume(&mut self, op: GizmoOpcode, gizmos: &mut Gizmos3D) -> Result<bool, GizmoCodecError> {
        match op {
            GizmoOpcode::WireBox3D | GizmoOpcode::Box3D => {
                let (pos, rot, size, c) = (
                    self.read_vec3()?,
                    self.read_quat()?,
                    self.read_vec3()?.abs(),
                    self.read_color()?,
                );
                let pose = NodePose3D::new(pos.to_script(), rot.to_script(), Vector3::ONE);
                if op == GizmoOpcode::Box3D {
                    gizmos.box_filled(pose, size.to_script(), c);
                } else {
                    gizmos.wire_box(pose, size.to_script(), c);
                }
            }
            GizmoOpcode::WireSphere3D | GizmoOpcode::Sphere3D => {
                let (center, r, c) = (self.read_vec3()?, self.read_f32()?, self.read_color()?);
                if op == GizmoOpcode::Sphere3D {
                    gizmos.sphere_filled(center.to_script(), r, c);
                } else {
                    gizmos.wire_sphere(center.to_script(), r, c);
                }
            }
            GizmoOpcode::Capsule3D | GizmoOpcode::Cylinder3D => {
                let (pos, rot, r, hh, c) = (
                    self.read_vec3()?,
                    self.read_quat()?,
                    self.read_f32()?,
                    self.read_f32()?,
                    self.read_color()?,
                );
                let pose = NodePose3D::new(pos.to_script(), rot.to_script(), Vector3::ONE);
                if op == GizmoOpcode::Capsule3D {
                    gizmos.capsule(pose, r, hh, c);
                } else {
                    gizmos.cylinder(pose, r, hh, c);
                }
            }
            GizmoOpcode::Cone3D => {
                let (apex, dir, len, ang, c) = (
                    self.read_vec3()?,
                    self.read_vec3()?,
                    self.read_f32()?,
                    self.read_f32()?,
                    self.read_color()?,
                );
                gizmos.cone(apex.to_script(), dir.to_script(), len, ang, c);
            }
            GizmoOpcode::Frustum3D => {
                let mut planes = [Plane::new(acacia_core::Vector3::UNIT_Y, 0.0); 6];
                for plane in &mut planes {
                    *plane = Plane::new(self.read_vec3()?.to_script(), self.read_f32()?);
                }
                let c = self.read_color()?;
                gizmos.frustum(&acacia_core::engine::frustum(planes), c);
            }
            GizmoOpcode::Plane3D => {
                let (pt, normal, size, c) = (
                    self.read_vec3()?,
                    self.read_vec3()?,
                    self.read_f32()?,
                    self.read_color()?,
                );
                gizmos.plane(pt.to_script(), normal.to_script(), size, c);
            }
            GizmoOpcode::WireMesh3D | GizmoOpcode::Mesh3D => {
                let (verts, indices, c) = (self.read_vec3_list()?, self.read_u32_list()?, self.read_color()?);
                if op == GizmoOpcode::Mesh3D {
                    gizmos.mesh_filled(script_slice(&verts), &indices, c);
                } else {
                    gizmos.wire_mesh(script_slice(&verts), &indices, c);
                }
            }
            GizmoOpcode::Triangle3D => {
                let (a, b, c, color) = (
                    self.read_vec3()?,
                    self.read_vec3()?,
                    self.read_vec3()?,
                    self.read_color()?,
                );
                gizmos.triangle(a.to_script(), b.to_script(), c.to_script(), color);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn decode_3d_helper(&mut self, op: GizmoOpcode, gizmos: &mut Gizmos3D) -> Result<bool, GizmoCodecError> {
        match op {
            GizmoOpcode::Arrow3D => {
                let (a, b, head, c) = (
                    self.read_vec3()?,
                    self.read_vec3()?,
                    self.read_f32()?,
                    self.read_color()?,
                );
                gizmos.arrow(a.to_script(), b.to_script(), head, c);
            }
            GizmoOpcode::Cross3D => {
                let (center, size, c) = (self.read_vec3()?, self.read_f32()?, self.read_color()?);
                gizmos.cross(center.to_script(), size, c);
            }
            GizmoOpcode::Marker3D => {
                let (pos, size_px, tag, c) = (self.read_vec3()?, self.read_f32()?, self.read_u8()?, self.read_color()?);
                let shape =
                    GizmoMarkerShape::from_u8(tag).ok_or(GizmoCodecError::InvalidEnumTag("marker_shape", tag))?;
                gizmos.marker(pos.to_script(), size_px, shape, c);
            }
            GizmoOpcode::Grid3D => {
                let (origin, normal, cell_size) = (self.read_vec3()?, self.read_vec3()?, self.read_vec2()?);
                let cells = [self.read_u32()?, self.read_u32()?];
                let c = self.read_color()?;
                gizmos.grid(
                    origin.to_script(),
                    normal.to_script(),
                    cell_size.to_script(),
                    cells[0],
                    cells[1],
                    c,
                );
            }
            GizmoOpcode::Axes3D => {
                let (origin, rot, size) = (self.read_vec3()?, self.read_quat()?, self.read_f32()?);
                gizmos.axes(NodePose3D::new(origin.to_script(), rot.to_script(), Vector3::ONE), size);
            }
            GizmoOpcode::Icon => {
                let (pos, texture, size_px, tint) = (
                    self.read_vec3()?,
                    self.read_texture()?,
                    self.read_f32()?,
                    self.read_color()?,
                );
                gizmos.icon(pos.to_script(), texture, size_px, tint);
            }
            GizmoOpcode::Label => {
                let (pos, font, c, text) = self.read_label()?;
                gizmos.label(pos.to_script(), text, c, font);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn try_handle_stack_op(
        &mut self,
        op: GizmoOpcode,
        recorder: &mut crate::recorder::GizmoRecorder,
        style_depth: &mut usize,
        matrix_depth: &mut usize,
    ) -> Result<bool, GizmoCodecError> {
        match op {
            GizmoOpcode::PushStyle => {
                if *style_depth >= MAX_STACK_DEPTH {
                    return Err(GizmoCodecError::StackOverflow);
                }
                let style = self.read_style()?;
                recorder.push_style(style);
                *style_depth += 1;
                Ok(true)
            }
            GizmoOpcode::PopStyle => {
                if *style_depth == 0 || !recorder.pop_style() {
                    return Err(GizmoCodecError::StackUnderflow);
                }
                *style_depth -= 1;
                Ok(true)
            }
            GizmoOpcode::PushMatrix => {
                if *matrix_depth >= MAX_STACK_DEPTH {
                    return Err(GizmoCodecError::StackOverflow);
                }
                let matrix = self.read_matrix()?;
                recorder.push_matrix(matrix);
                *matrix_depth += 1;
                Ok(true)
            }
            GizmoOpcode::PopMatrix => {
                if *matrix_depth == 0 || !recorder.pop_matrix() {
                    return Err(GizmoCodecError::StackUnderflow);
                }
                *matrix_depth -= 1;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn finish_stacks(
        recorder: &mut crate::recorder::GizmoRecorder,
        style_depth: usize,
        matrix_depth: usize,
    ) -> Result<(), GizmoCodecError> {
        for _ in 0..style_depth {
            recorder.pop_style();
        }
        for _ in 0..matrix_depth {
            recorder.pop_matrix();
        }
        if style_depth > 0 || matrix_depth > 0 {
            return Err(GizmoCodecError::UnbalancedStack {
                style_depth,
                matrix_depth,
            });
        }
        Ok(())
    }

    fn read_style(&mut self) -> Result<GizmoStyle, GizmoCodecError> {
        let color = self.read_color()?;
        let line_width_px = self.read_f32()?;
        let depth_tag = self.read_u8()?;
        let line_tag = self.read_u8()?;
        let join_tag = self.read_u8()?;
        let cap_tag = self.read_u8()?;
        let dash_period_px = self.read_f32()?;
        let duration_secs = self.read_f32()?;
        let occluded_alpha = self.read_f32()?;
        let group = GizmoGroup(self.read_u16()?);
        let layer_mask = RenderLayerMask::new(self.read_u32()?);

        let depth_mode = crate::engine::depth_mode_from_raw(depth_tag, occluded_alpha)
            .ok_or(GizmoCodecError::InvalidEnumTag("depth_mode", depth_tag))?;
        let line_style =
            GizmoLineStyle::from_u8(line_tag).ok_or(GizmoCodecError::InvalidEnumTag("line_style", line_tag))?;
        let join = GizmoLineJoin::from_u8(join_tag).ok_or(GizmoCodecError::InvalidEnumTag("join", join_tag))?;
        let cap = GizmoCap::from_u8(cap_tag).ok_or(GizmoCodecError::InvalidEnumTag("cap", cap_tag))?;

        Ok(GizmoStyle {
            color,
            line_width_px: line_width_px.max(0.25),
            depth_mode,
            line_style,
            join,
            cap,
            dash_period_px: dash_period_px.max(1.0),
            duration_secs: duration_secs.max(0.0),
            group,
            layer_mask,
        })
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8], GizmoCodecError> {
        let end = self.offset.checked_add(len).ok_or(GizmoCodecError::UnexpectedEof)?;
        if end > self.bytes.len() {
            return Err(GizmoCodecError::UnexpectedEof);
        }
        let slice = &self.bytes[self.offset..end];
        self.offset = end;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8, GizmoCodecError> {
        Ok(self.read_bytes(1)?[0])
    }

    fn read_u16(&mut self) -> Result<u16, GizmoCodecError> {
        let b = self.read_bytes(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn read_u32(&mut self) -> Result<u32, GizmoCodecError> {
        let b = self.read_bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_u64(&mut self) -> Result<u64, GizmoCodecError> {
        let b = self.read_bytes(8)?;
        Ok(u64::from_le_bytes(b.try_into().expect("8 bytes")))
    }

    // A texture reference as `GizmoCommandEncoder::icon` writes it, checked by
    // the rule the C ABI's `FfiTextureRef` decoder uses.
    fn read_texture(&mut self) -> Result<TextureRef, GizmoCodecError> {
        let kind = self.read_u8()?;
        let handle = self.read_u64()?;
        let raw: [u8; 16] = self.read_bytes(16)?.try_into().expect("16 bytes");
        texture_ref_from_wire(kind, handle, asset_id_from_bytes(raw)).map_err(GizmoCodecError::InvalidTexture)
    }

    fn read_f32(&mut self) -> Result<f32, GizmoCodecError> {
        let b = self.read_bytes(4)?;
        let val = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        if !val.is_finite() {
            return Err(GizmoCodecError::NonFiniteFloat);
        }
        Ok(val)
    }

    fn read_matrix(&mut self) -> Result<Mat4, GizmoCodecError> {
        let mut cols = [0.0f32; 16];
        for c in &mut cols {
            *c = self.read_f32()?;
        }
        Ok(Mat4::from_cols_array(&cols))
    }

    fn read_vec2(&mut self) -> Result<Vec2, GizmoCodecError> {
        Ok(Vec2::new(self.read_f32()?, self.read_f32()?))
    }

    fn read_vec3(&mut self) -> Result<Vec3, GizmoCodecError> {
        Ok(Vec3::new(self.read_f32()?, self.read_f32()?, self.read_f32()?))
    }

    fn read_quat(&mut self) -> Result<Quat, GizmoCodecError> {
        let q = Quat::from_xyzw(self.read_f32()?, self.read_f32()?, self.read_f32()?, self.read_f32()?);
        Ok(if q.length_squared() > 1e-8 {
            q.normalize()
        } else {
            Quat::IDENTITY
        })
    }

    fn read_color(&mut self) -> Result<Color, GizmoCodecError> {
        Ok(acacia_core::engine::color(
            self.read_f32()?,
            self.read_f32()?,
            self.read_f32()?,
            self.read_f32()?,
        ))
    }

    fn read_count(&mut self) -> Result<usize, GizmoCodecError> {
        let count = self.read_u32()? as usize;
        if count > MAX_COMMAND_ELEMENTS {
            return Err(GizmoCodecError::CountOverflow(count));
        }
        Ok(count)
    }

    fn read_vec2_list(&mut self) -> Result<Vec<Vec2>, GizmoCodecError> {
        let count = self.read_count()?;
        let mut list = Vec::with_capacity(count);
        for _ in 0..count {
            list.push(self.read_vec2()?);
        }
        Ok(list)
    }

    fn read_vec3_list(&mut self) -> Result<Vec<Vec3>, GizmoCodecError> {
        let count = self.read_count()?;
        let mut list = Vec::with_capacity(count);
        for _ in 0..count {
            list.push(self.read_vec3()?);
        }
        Ok(list)
    }

    fn read_u32_list(&mut self) -> Result<Vec<u32>, GizmoCodecError> {
        let count = self.read_count()?;
        let mut list = Vec::with_capacity(count);
        for _ in 0..count {
            list.push(self.read_u32()?);
        }
        Ok(list)
    }

    fn read_label(&mut self) -> Result<(Vec3, f32, Color, String), GizmoCodecError> {
        let pos = self.read_vec3()?;
        let font = self.read_f32()?;
        let color = self.read_color()?;
        let len = self.read_count()?;
        let raw = self.read_bytes(len)?;
        let text = core::str::from_utf8(raw)
            .map_err(|_| GizmoCodecError::InvalidUtf8)?
            .to_owned();
        Ok((pos, font, color, text))
    }
}

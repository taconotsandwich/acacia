use acacia_core::Color;
use acacia_core::engine::{ToGlam, ToScript, script_slice};
use glam::{Vec2, Vec3};

use super::{
    GUIDE_DASH_PX, GizmoCameraView, HOT_WIDTH_GAIN_PX, LINE_WIDTH_PX, THIN_LINE_WIDTH_PX, TransformGizmoPalette,
    TransformGizmoPart, TransformGizmoState,
};
use crate::gizmos3d::Gizmos3D;
use crate::style::{GizmoLineStyle, GizmoMarkerShape};

pub(super) fn linear_to_oklab([r, g, b]: [f32; 3]) -> [f32; 3] {
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_99 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

pub(super) fn oklab_to_linear([lightness, a, b]: [f32; 3]) -> [f32; 3] {
    let l = (lightness + 0.396_337_77 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

pub(super) fn draw_front_hemisphere_arc(
    gizmos: &mut Gizmos3D,
    origin: Vec3,
    normal: Vec3,
    u_hint: Vec3,
    radius: f32,
    view_dir: Vec3,
    color: Color,
) {
    let n = normal.try_normalize().unwrap_or(Vec3::Z);
    let ortho = u_hint - n * u_hint.dot(n);
    let u = ortho.try_normalize().unwrap_or(Vec3::X);
    let v = n.cross(u).normalize();
    let segs = 48;
    let mut span: Vec<Vec3> = Vec::with_capacity(segs + 1);
    for i in 0..=segs {
        let ang = core::f32::consts::TAU * (i as f32 / segs as f32);
        let dir = (u * ang.cos() + v * ang.sin()).normalize();
        if dir.dot(view_dir) >= -0.05 {
            span.push(origin + dir * radius);
        } else if span.len() >= 2 {
            gizmos.polyline(script_slice(&span), false, color);
            span.clear();
        } else {
            span.clear();
        }
    }
    if span.len() >= 2 {
        gizmos.polyline(script_slice(&span), false, color);
    }
}

/// The logical line width of `part`: wider while hovered or dragged.
pub(super) fn hot_width(state: &TransformGizmoState, part: TransformGizmoPart) -> f32 {
    if state.active == part || state.hovered == part {
        LINE_WIDTH_PX + HOT_WIDTH_GAIN_PX
    } else {
        LINE_WIDTH_PX
    }
}

pub(super) fn draw_drag_guides(
    gizmos: &mut Gizmos3D,
    state: &TransformGizmoState,
    camera: &GizmoCameraView,
    scale: f32,
    (ax, ay, az): (Vec3, Vec3, Vec3),
    palette: &TransformGizmoPalette,
) {
    gizmos.marker(
        state.start_pose.position,
        camera.px(6.0),
        GizmoMarkerShape::Ring,
        palette.ghost,
    );
    let mut gizmos = gizmos.with_line_style(GizmoLineStyle::Dashed);
    let mut gizmos = gizmos.with_line_width(camera.px(THIN_LINE_WIDTH_PX));
    let mut gizmos = gizmos.with_dash_period(camera.px(2.0 * GUIDE_DASH_PX));
    gizmos.line(state.start_pose.position, state.pose.position, palette.guide);
    let guide_axis = match state.active {
        TransformGizmoPart::AxisX => Some(ax),
        TransformGizmoPart::AxisY => Some(ay),
        TransformGizmoPart::AxisZ => Some(az),
        _ => None,
    };
    if let Some(axis) = guide_axis {
        let ext = scale * 4.0;
        gizmos.line(
            (state.pose.position.to_glam() - axis * ext).to_script(),
            (state.pose.position.to_glam() + axis * ext).to_script(),
            palette.ghost,
        );
    }
}

pub(crate) fn point_segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let len_sq = ab.length_squared();
    if len_sq < 1e-6 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

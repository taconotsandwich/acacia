//! Paged per-channel `CurveEditor<Bezier2DCurveDomain>` controls, Bezier handle
//! application, and isolated `SkeletalClipPreview2D` scrubbing for
//! [`SkeletonAuthoringWindow2D`].

use acacia_animation2d::tracks::validate_bezier_handles_2d;
use acacia_editor_rs::{
    CurveDomain, CurveEdit, CurveEditor, CurvePoint, CurveSurface, EditorGui, Value, bind_curve, json,
};

use crate::authoring::clip_keys::linear_bezier_handles;
use crate::authoring::{ChannelKeyEdit2D, ClipChannelDescriptor2D, ScalarSpanCurve2D};
use crate::curve_domain::{Bezier2DCurveDomain, Bezier2DSpanMode};
use crate::routes::api;

use super::{BoxError, SkeletonAuthoringWindow2D, is_click};

const CURVE_ID: &str = "anim2d-curve";
pub(super) const CURVE_SIZE: [f32; 2] = [360.0, 140.0];
const CURVE_CAPACITY: usize = 8;
const CURVE_PAGE_STEP: usize = CURVE_CAPACITY - 1;
pub(super) const CURVE_HANDLE_PX: f32 = 10.0;
const FRAME_STEP_SECONDS: f32 = 1.0 / 30.0;

fn curve_surface() -> CurveSurface {
    CurveSurface {
        id: CURVE_ID.to_owned(),
        size: CURVE_SIZE,
        capacity: CURVE_CAPACITY,
        handle: CURVE_HANDLE_PX,
    }
}

pub(super) fn placeholder_curve() -> CurveEditor<Bezier2DCurveDomain> {
    CurveEditor::new(
        curve_surface(),
        Bezier2DCurveDomain::new(1.0, [-1.0, 1.0], ""),
        vec![CurvePoint::new(0.0, 0.0, Bezier2DSpanMode::Linear)],
    )
    .expect("valid placeholder 2D curve")
}

fn span_to_domain(span: ScalarSpanCurve2D) -> Bezier2DSpanMode {
    match span {
        ScalarSpanCurve2D::Linear => Bezier2DSpanMode::Linear,
        ScalarSpanCurve2D::Stepped => Bezier2DSpanMode::Stepped,
        ScalarSpanCurve2D::Bezier(h) => Bezier2DSpanMode::Bezier(h),
    }
}

fn domain_to_span(mode: Bezier2DSpanMode) -> ScalarSpanCurve2D {
    match mode {
        Bezier2DSpanMode::Linear => ScalarSpanCurve2D::Linear,
        Bezier2DSpanMode::Stepped => ScalarSpanCurve2D::Stepped,
        Bezier2DSpanMode::Bezier(h) => ScalarSpanCurve2D::Bezier(h),
    }
}

fn curve_mut(window: &mut SkeletonAuthoringWindow2D) -> &mut CurveEditor<Bezier2DCurveDomain> {
    &mut window.curve
}

impl SkeletonAuthoringWindow2D {
    pub(super) fn bind_curve_and_preview(&self, gui: &EditorGui<Self>) -> Result<(), BoxError> {
        bind_curve(gui, &curve_surface(), curve_mut, |window, _, edit| {
            window.commit_curve_gesture(edit)
        })?;
        for (id, delta) in [
            ("curve-timeline-prev", -1_isize),
            ("curve-timeline-next", 1),
            ("curve-channel-prev", -1),
            ("curve-channel-next", 1),
        ] {
            gui.on_action(id, move |window, _, action| {
                if is_click(action) && !window.channels.is_empty() {
                    let len = window.channels.len() as isize;
                    window.channel_cursor = (window.channel_cursor as isize + delta).rem_euclid(len) as usize;
                    window.curve_key_offset = 0;
                    window.rebuild_curve_from_channel(true);
                    window.paint()?;
                }
                Ok(())
            })?;
        }
        gui.on_action("curve-page-prev", |window, _, action| {
            if is_click(action) {
                window.step_curve_page(false)?;
            }
            Ok(())
        })?;
        gui.on_action("curve-page-next", |window, _, action| {
            if is_click(action) {
                window.step_curve_page(true)?;
            }
            Ok(())
        })?;
        gui.on_action("curve-mode-linear", |window, _, action| {
            if is_click(action) {
                window.apply_linear_mode()?;
            }
            Ok(())
        })?;
        gui.on_action("curve-mode-stepped", |window, _, action| {
            if is_click(action) {
                window.apply_whole_key_curve(json!("stepped"))?;
            }
            Ok(())
        })?;
        for id in ["curve-mode-bezier", "curve-apply-handles"] {
            gui.on_action(id, |window, _, action| {
                if is_click(action) {
                    window.apply_bezier_handles()?;
                }
                Ok(())
            })?;
        }
        gui.on_action("preview-step-back", |window, _, action| {
            if is_click(action) {
                window.step_scrub(-FRAME_STEP_SECONDS)?;
            }
            Ok(())
        })?;
        gui.on_action("preview-step-forward", |window, _, action| {
            if is_click(action) {
                window.step_scrub(FRAME_STEP_SECONDS)?;
            }
            Ok(())
        })?;
        gui.on_action("preview-scrub", |window, _, action| {
            if is_click(action) {
                window.scrub_preview()?;
            }
            Ok(())
        })?;
        Ok(())
    }

    fn step_curve_page(&mut self, forward: bool) -> Result<(), BoxError> {
        let total = self.channels.get(self.channel_cursor).map_or(0, |c| c.keys.len());
        if total <= CURVE_CAPACITY {
            self.curve_key_offset = 0;
            return Ok(());
        }
        if forward {
            if self.curve_key_offset + CURVE_CAPACITY < total {
                self.curve_key_offset = (self.curve_key_offset + CURVE_PAGE_STEP).min(total.saturating_sub(2));
            }
        } else {
            self.curve_key_offset = self.curve_key_offset.saturating_sub(CURVE_PAGE_STEP);
        }
        self.rebuild_curve_from_channel(true);
        self.paint()
    }

    fn commit_curve_gesture(&mut self, edit: &CurveEdit<Bezier2DSpanMode>) -> Result<(), BoxError> {
        let Some(ch) = self.channels.get(self.channel_cursor).cloned() else {
            return Ok(());
        };
        let start = self.curve_key_offset.min(ch.keys.len());
        let end = (start + CURVE_CAPACITY).min(ch.keys.len());
        let edited_window: Vec<ChannelKeyEdit2D> = edit
            .points
            .iter()
            .enumerate()
            .map(|(idx, pt)| {
                let curve = match pt.interpolation {
                    Bezier2DSpanMode::Bezier(h) => {
                        let next_x = edit
                            .points
                            .get(idx + 1)
                            .map(|n| n.x)
                            .or_else(|| ch.keys.get(end).map(|k| f64::from(k.time)))
                            .unwrap_or(pt.x + 1.0);
                        let clamped = self.curve.domain().clamp_bezier_handles(pt.x, next_x, h).unwrap_or(h);
                        ScalarSpanCurve2D::Bezier(clamped)
                    }
                    other => domain_to_span(other),
                };
                ChannelKeyEdit2D {
                    time: pt.x as f32,
                    value: pt.y as f32,
                    curve,
                }
            })
            .collect();

        let mut merged = Vec::with_capacity(start + edited_window.len() + (ch.keys.len() - end));
        merged.extend_from_slice(&ch.keys[..start]);
        merged.extend(edited_window);
        merged.extend_from_slice(&ch.keys[end..]);

        self.invoke(
            api::EDITOR_SESSION_ANIMATION2D_SET_CLIP_CHANNEL_KEYS,
            json!({
                "assetId": self.clip_id,
                "timelineIndex": ch.timeline_index,
                "channelIndex": ch.channel_index,
                "keys": merged,
            }),
        )?;
        self.sync_from_session(false)?;
        self.paint()
    }

    fn apply_whole_key_curve(&mut self, curve_arg: Value) -> Result<(), BoxError> {
        let Some(ch) = self.channels.get(self.channel_cursor).cloned() else {
            return Ok(());
        };
        let local_idx = self.curve.selected().unwrap_or(0);
        let global_idx = self.curve_key_offset + local_idx;
        if global_idx >= ch.keys.len() {
            return Ok(());
        }
        self.invoke(
            api::EDITOR_SESSION_ANIMATION2D_SET_CLIP_KEY_CURVE,
            json!({
                "assetId": self.clip_id,
                "timelineIndex": ch.timeline_index,
                "keyIndex": global_idx,
                "curve": curve_arg,
            }),
        )?;
        self.sync_from_session(false)?;
        self.rebuild_curve_from_channel(true);
        self.paint()
    }

    fn apply_linear_mode(&mut self) -> Result<(), BoxError> {
        let Some(ch) = self.channels.get(self.channel_cursor) else {
            return Ok(());
        };
        let global_idx = self.curve_key_offset + self.curve.selected().unwrap_or(0);
        if ch.keys.get(global_idx).map(|k| k.curve) == Some(ScalarSpanCurve2D::Stepped) {
            self.apply_whole_key_curve(json!("linear"))
        } else {
            self.apply_selected_span_curve(ScalarSpanCurve2D::Linear)
        }
    }

    fn apply_selected_span_curve(&mut self, span: ScalarSpanCurve2D) -> Result<(), BoxError> {
        let Some(ch) = self.channels.get(self.channel_cursor).cloned() else {
            return Ok(());
        };
        let local_idx = self.curve.selected().unwrap_or(0);
        let global_idx = self.curve_key_offset + local_idx;
        let mut full_keys = ch.keys;
        let Some(target) = full_keys.get_mut(global_idx) else {
            return Ok(());
        };
        target.curve = span;
        self.invoke(
            api::EDITOR_SESSION_ANIMATION2D_SET_CLIP_CHANNEL_KEYS,
            json!({
                "assetId": self.clip_id,
                "timelineIndex": ch.timeline_index,
                "channelIndex": ch.channel_index,
                "keys": full_keys,
            }),
        )?;
        self.sync_from_session(false)?;
        self.rebuild_curve_from_channel(true);
        self.paint()
    }

    fn apply_bezier_handles(&mut self) -> Result<(), BoxError> {
        let parsed = [
            self.handles_text[0].trim().parse::<f32>().unwrap_or(0.25),
            self.handles_text[1].trim().parse::<f32>().unwrap_or(0.0),
            self.handles_text[2].trim().parse::<f32>().unwrap_or(0.75),
            self.handles_text[3].trim().parse::<f32>().unwrap_or(0.0),
        ];
        let Some(ch) = self.channels.get(self.channel_cursor).cloned() else {
            return Ok(());
        };
        let local_idx = self.curve.selected().unwrap_or(0);
        let global_idx = self.curve_key_offset + local_idx;
        let lo_t = ch.keys.get(global_idx).map_or(0.0, |k| k.time);
        let hi_t = ch.keys.get(global_idx + 1).map_or(lo_t + 1.0, |k| k.time);
        if parsed.iter().any(|v| !v.is_finite()) || !lo_t.is_finite() || !hi_t.is_finite() || lo_t > hi_t {
            return Err("Bezier handle coordinates and key times must be finite with t0 <= t1".into());
        }
        let clamped = [
            parsed[0].clamp(lo_t, hi_t),
            parsed[1],
            parsed[2].clamp(lo_t, hi_t),
            parsed[3],
        ];
        validate_bezier_handles_2d(lo_t, hi_t, clamped)?;
        if ch.keys.get(global_idx).map(|k| k.curve) == Some(ScalarSpanCurve2D::Stepped) {
            if ch.channel_count <= 1 {
                self.apply_whole_key_curve(json!(clamped))
            } else {
                let per_channel: Vec<[f32; 4]> = (0..ch.channel_count)
                    .map(|idx| {
                        if idx == ch.channel_index {
                            clamped
                        } else {
                            let sib = self
                                .channels
                                .iter()
                                .find(|c| c.timeline_index == ch.timeline_index && c.channel_index == idx);
                            let v0 = sib.and_then(|c| c.keys.get(global_idx)).map_or(0.0, |k| k.value);
                            let v1 = sib.and_then(|c| c.keys.get(global_idx + 1)).map_or(v0, |k| k.value);
                            linear_bezier_handles(lo_t, v0, hi_t, v1)
                        }
                    })
                    .collect();
                self.apply_whole_key_curve(json!(per_channel))
            }
        } else {
            self.apply_selected_span_curve(ScalarSpanCurve2D::Bezier(clamped))
        }
    }

    fn step_scrub(&mut self, delta: f32) -> Result<(), BoxError> {
        let cur = self.preview_time.trim().parse::<f32>().unwrap_or(0.0);
        let next = (cur + delta).clamp(0.0, self.clip_duration.max(0.0));
        self.preview_time = format!("{next:.3}");
        self.key_time.clone_from(&self.preview_time);
        self.scrub_preview()
    }

    fn scrub_preview(&mut self) -> Result<(), BoxError> {
        let time = self.preview_time.trim().parse::<f32>().unwrap_or(0.0).max(0.0);
        self.invoke(
            api::EDITOR_SESSION_ANIMATION2D_SCRUB_CLIP_PREVIEW,
            json!({
                "clipAssetId": self.clip_id,
                "time": time,
            }),
        )?;
        self.dirty_fields.remove("preview-time");
        self.dirty_fields.remove("tool-key-time");
        self.sync_from_session(false)?;
        self.paint()
    }

    pub(super) fn rebuild_curve_from_channel(&mut self, force_new_domain: bool) {
        let Some(ch) = self.channels.get(self.channel_cursor) else {
            self.curve_key_offset = 0;
            self.curve_window_keys.clear();
            return;
        };
        if ch.keys.is_empty() {
            self.curve_key_offset = 0;
            self.curve_window_keys.clear();
            return;
        }
        if ch.keys.len() <= CURVE_CAPACITY {
            self.curve_key_offset = 0;
        } else if self.curve_key_offset >= ch.keys.len() {
            self.curve_key_offset = ch.keys.len().saturating_sub(CURVE_CAPACITY);
        }
        let start = self.curve_key_offset;
        let end = (start + CURVE_CAPACITY).min(ch.keys.len());
        let window_slice = &ch.keys[start..end];
        let points: Vec<CurvePoint<Bezier2DSpanMode>> = window_slice
            .iter()
            .map(|k| CurvePoint::new(f64::from(k.time), f64::from(k.value), span_to_domain(k.curve)))
            .collect();

        let sig = (self.clip_id.clone(), ch.timeline_index, ch.channel_index, start);
        if !force_new_domain && self.curve_signature.as_ref() == Some(&sig) {
            if self.curve_window_keys == window_slice {
                return;
            }
            for pt in &points {
                if !self.curve.domain().interpolations().contains(&pt.interpolation) {
                    return self.rebuild_curve_from_channel(true);
                }
            }
            if self.curve.set_points(points.clone()).is_ok() {
                self.curve_window_keys = window_slice.to_vec();
                return;
            }
        }
        let domain = self.build_window_curve_domain(ch, start, end, &points);
        if let Ok(editor) = CurveEditor::new(curve_surface(), domain, points) {
            self.curve = editor;
            self.curve_signature = Some(sig);
            self.curve_window_keys = window_slice.to_vec();
        }
    }

    fn build_window_curve_domain(
        &self,
        ch: &ClipChannelDescriptor2D,
        start: usize,
        end: usize,
        points: &[CurvePoint<Bezier2DSpanMode>],
    ) -> Bezier2DCurveDomain {
        let mut min_y = points[0].y;
        let mut max_y = points[0].y;
        for pt in points {
            min_y = min_y.min(pt.y);
            max_y = max_y.max(pt.y);
            if let Bezier2DSpanMode::Bezier([_, cy1, _, cy2]) = pt.interpolation {
                min_y = min_y.min(f64::from(cy1)).min(f64::from(cy2));
                max_y = max_y.max(f64::from(cy1)).max(f64::from(cy2));
            }
        }
        let first_x = points.first().map_or(0.0, |p| p.x);
        let last_x = points.last().map_or(1.0, |p| p.x);
        let min_t = if start > 0 {
            (f64::from(ch.keys[start - 1].time) + 1e-4).min(first_x)
        } else {
            0.0_f64.min(first_x)
        };
        let max_t = if end < ch.keys.len() {
            (f64::from(ch.keys[end].time) - 1e-4).max(last_x).max(min_t + 1e-3)
        } else {
            f64::from(self.clip_duration).max(last_x).max(min_t + 0.1)
        };
        let pad = ((max_y - min_y).abs() * 0.5).max(2.0);
        Bezier2DCurveDomain::new(max_t, [min_y - pad, max_y + pad], ch.unit.clone())
            .with_time_range(min_t, max_t)
            .with_span_modes(points.iter().map(|p| p.interpolation))
    }

    pub(super) fn current_channel_label(&self) -> String {
        let Some(ch) = self.channels.get(self.channel_cursor) else {
            return "No scalar channel".into();
        };
        if ch.keys.len() > CURVE_CAPACITY {
            let end = (self.curve_key_offset + CURVE_CAPACITY).min(ch.keys.len());
            format!("{} [{}..{}/{}]", ch.label, self.curve_key_offset, end, ch.keys.len())
        } else {
            ch.label.clone()
        }
    }
}

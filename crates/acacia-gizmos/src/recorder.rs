use acacia_core::Color;
use glam::Mat4;

use crate::config::GizmoConfigStore;
use crate::stream::{GizmoBatchTransform, GizmoPrimitiveBatch, GroupedBatches};
use crate::style::{GizmoCap, GizmoDepthMode, GizmoGroup, GizmoLineJoin, GizmoLineStyle, GizmoStyle};

#[derive(Clone, Copy, Debug)]
pub enum ScopeKind {
    Style,
    Matrix,
}

#[derive(Clone, Copy, Debug)]
pub enum RetainedScopeRestore {
    Style(GizmoStyle),
    Matrix(Mat4),
}

pub trait GizmoScopeTarget2D {
    type Restore: Copy;

    fn push_style_scope(&mut self, style: GizmoStyle) -> Self::Restore;
    fn push_matrix_scope(&mut self, matrix: Mat4) -> Self::Restore;
    fn restore_scope(&mut self, restore: Self::Restore);
}

pub trait GizmoScopeTarget3D {
    type Restore: Copy;

    fn push_style_scope(&mut self, style: GizmoStyle) -> Self::Restore;
    fn push_matrix_scope(&mut self, matrix: Mat4) -> Self::Restore;
    fn restore_scope(&mut self, restore: Self::Restore);
}

/// Whether gizmo calls draw in this build. The editor (`authoring`) and
/// development builds (`debug_assertions`) draw; a release player keeps the
/// whole API, and every call records nothing.
pub(crate) const BUILD_DRAWS_GIZMOS: bool = cfg!(any(debug_assertions, feature = "authoring"));

/// Shared internal state backing [`crate::Gizmos2D`] and [`crate::Gizmos3D`].
#[derive(Clone, Debug)]
pub(crate) struct GizmoRecorder {
    pub(crate) is_2d: bool,
    /// False in a release player: [`GizmoRecorder::emit`] then records
    /// nothing. The host sets it when it creates the resource, so a plugin
    /// image built another way still follows the host.
    pub(crate) draws: bool,
    pub(crate) style_stack: Vec<GizmoStyle>,
    pub(crate) matrix_stack: Vec<Mat4>,
    pub(crate) immediate: GroupedBatches,
    pub(crate) timed: Vec<TimedBucket>,
    /// What a retained gizmo records: one batch, whatever the group and
    /// duration of its styles. `None` for the world's own recorders.
    pub(crate) retained: Option<GizmoPrimitiveBatch>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TimedBucket {
    pub(crate) remaining_secs: f32,
    pub(crate) group: GizmoGroup,
    pub(crate) batch: GizmoPrimitiveBatch,
}

impl GizmoRecorder {
    pub(crate) fn new(is_2d: bool) -> Self {
        Self {
            is_2d,
            draws: BUILD_DRAWS_GIZMOS,
            style_stack: vec![GizmoStyle::DEFAULT],
            matrix_stack: vec![Mat4::IDENTITY],
            immediate: GroupedBatches::default(),
            timed: Vec::new(),
            retained: None,
        }
    }

    /// A recorder whose draws all land in one retained batch.
    pub(crate) fn retaining(is_2d: bool, draws: bool) -> Self {
        Self {
            draws,
            retained: Some(GizmoPrimitiveBatch::default()),
            ..Self::new(is_2d)
        }
    }

    /// Draw `gizmo` at `pose`: its shapes keep the style they were recorded
    /// with, tinted by the current color and on the current layers.
    pub(crate) fn stamp(&mut self, pose: Mat4, gizmo: &GizmoPrimitiveBatch) {
        if gizmo.is_empty() {
            return;
        }
        self.emit(|batch, style, matrix, is_2d| {
            batch.extend_filtered(
                gizmo,
                &GizmoBatchTransform {
                    matrix: matrix * pose,
                    tint: Some(style.color),
                    layer_override: Some(style.layer_mask.value()),
                    is_2d_override: Some(is_2d),
                    ..Default::default()
                },
            );
        });
    }

    pub(crate) fn current_style(&self) -> GizmoStyle {
        self.style_stack.last().copied().unwrap_or(GizmoStyle::DEFAULT)
    }

    pub(crate) fn current_matrix(&self) -> Mat4 {
        self.matrix_stack.last().copied().unwrap_or(Mat4::IDENTITY)
    }

    pub(crate) fn push_style(&mut self, style: GizmoStyle) {
        self.style_stack.push(style);
    }

    pub(crate) fn pop_style(&mut self) -> bool {
        if self.style_stack.len() > 1 {
            self.style_stack.pop();
            true
        } else {
            false
        }
    }

    pub(crate) fn push_matrix(&mut self, matrix: Mat4) {
        let combined = self.current_matrix() * matrix;
        self.matrix_stack.push(combined);
    }

    pub(crate) fn pop_matrix(&mut self) -> bool {
        if self.matrix_stack.len() > 1 {
            self.matrix_stack.pop();
            true
        } else {
            false
        }
    }

    pub(crate) fn pop_scope(&mut self, kind: ScopeKind) {
        match kind {
            ScopeKind::Style => {
                self.pop_style();
            }
            ScopeKind::Matrix => {
                self.pop_matrix();
            }
        }
    }

    /// Access target batch for the current style's duration and group.
    pub(crate) fn emit<F>(&mut self, draw: F)
    where
        F: FnOnce(&mut GizmoPrimitiveBatch, GizmoStyle, Mat4, bool),
    {
        if !self.draws {
            return;
        }
        let style = self.current_style();
        let matrix = self.current_matrix();
        let is_2d = self.is_2d;
        if let Some(batch) = &mut self.retained {
            draw(batch, style, matrix, is_2d);
            return;
        }
        if style.duration_secs > 0.0 {
            if let Some(last) = self.timed.last_mut()
                && last.group == style.group
                && (last.remaining_secs - style.duration_secs).abs() < 1e-4
            {
                draw(&mut last.batch, style, matrix, is_2d);
                return;
            }
            let mut batch = GizmoPrimitiveBatch::default();
            draw(&mut batch, style, matrix, is_2d);
            if !batch.is_empty() {
                self.timed.push(TimedBucket {
                    remaining_secs: style.duration_secs,
                    group: style.group,
                    batch,
                });
            }
        } else {
            let batch = self.immediate.batch_mut(style.group);
            draw(batch, style, matrix, is_2d);
        }
    }

    pub(crate) fn collect_into(&self, config: &GizmoConfigStore, out: &mut GizmoPrimitiveBatch) {
        if !config.is_enabled() {
            return;
        }
        for (group, batch) in &self.immediate.by_group {
            out.extend_filtered(
                batch,
                &GizmoBatchTransform {
                    line_width_scale: config.global_line_width_scale,
                    group: config.group(*group),
                    ..Default::default()
                },
            );
        }
        for entry in &self.timed {
            out.extend_filtered(
                &entry.batch,
                &GizmoBatchTransform {
                    line_width_scale: config.global_line_width_scale,
                    group: config.group(entry.group),
                    ..Default::default()
                },
            );
        }
    }

    pub(crate) fn clear_all(&mut self) {
        self.immediate.clear();
        self.timed.clear();
    }

    pub(crate) fn tick_and_clear_immediate(&mut self, delta_secs: f32) {
        self.immediate.clear();
        let dt = delta_secs.max(0.0);
        if dt > 0.0 {
            for entry in &mut self.timed {
                entry.remaining_secs -= dt;
            }
        }
        self.timed.retain(|entry| entry.remaining_secs > 0.0);
    }

    #[cfg(test)]
    pub(crate) fn timed_count(&self) -> usize {
        self.timed.len()
    }

    #[cfg(test)]
    pub(crate) fn batch_for_test(&self, group: crate::GizmoGroup) -> GizmoPrimitiveBatch {
        let mut batches = self.immediate.by_group.iter().filter(|(g, _)| *g == group);
        batches.next().map(|(_, batch)| batch.clone()).unwrap_or_default()
    }

    #[cfg(test)]
    pub(crate) fn total_segments(&self) -> usize {
        let imm: usize = self.immediate.by_group.iter().map(|(_, b)| b.segments.len()).sum();
        let timed: usize = self.timed.iter().map(|t| t.batch.segments.len()).sum();
        imm + timed
    }

    #[cfg(test)]
    pub(crate) fn total_triangles(&self) -> usize {
        let imm: usize = self.immediate.by_group.iter().map(|(_, b)| b.triangles.len()).sum();
        let timed: usize = self.timed.iter().map(|t| t.batch.triangles.len()).sum();
        imm + timed
    }

    #[cfg(test)]
    pub(crate) fn total_markers(&self) -> usize {
        let imm: usize = self.immediate.by_group.iter().map(|(_, b)| b.markers.len()).sum();
        let timed: usize = self.timed.iter().map(|t| t.batch.markers.len()).sum();
        imm + timed
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.total_segments() == 0
            && self.total_triangles() == 0
            && self.total_markers() == 0
            && self.timed_count() == 0
    }
}

macro_rules! define_gizmo_scope {
    ($scope:ident, $default_target:ident, $trait:ident, $doc:expr) => {
        #[doc = $doc]
        pub struct $scope<'a, T: crate::recorder::$trait = $default_target> {
            inner: &'a mut T,
            restore: T::Restore,
        }

        impl<'a, T: crate::recorder::$trait> $scope<'a, T> {
            pub(crate) fn style(inner: &'a mut T, style: GizmoStyle) -> Self {
                let restore = inner.push_style_scope(style);
                Self { inner, restore }
            }

            pub(crate) fn matrix(inner: &'a mut T, matrix: glam::Mat4) -> Self {
                let restore = inner.push_matrix_scope(matrix);
                Self { inner, restore }
            }
        }

        impl<T: crate::recorder::$trait> core::ops::Deref for $scope<'_, T> {
            type Target = T;

            fn deref(&self) -> &T {
                self.inner
            }
        }

        impl<T: crate::recorder::$trait> core::ops::DerefMut for $scope<'_, T> {
            fn deref_mut(&mut self) -> &mut T {
                self.inner
            }
        }

        impl<T: crate::recorder::$trait> Drop for $scope<'_, T> {
            fn drop(&mut self) {
                self.inner.restore_scope(self.restore);
            }
        }

        impl crate::recorder::$trait for $default_target {
            type Restore = crate::recorder::ScopeKind;

            fn push_style_scope(&mut self, style: GizmoStyle) -> Self::Restore {
                self.recorder.push_style(style);
                crate::recorder::ScopeKind::Style
            }

            fn push_matrix_scope(&mut self, matrix: glam::Mat4) -> Self::Restore {
                self.recorder.push_matrix(matrix);
                crate::recorder::ScopeKind::Matrix
            }

            fn restore_scope(&mut self, restore: Self::Restore) {
                self.recorder.pop_scope(restore);
            }
        }
    };
}

pub(crate) use define_gizmo_scope;

pub(crate) fn style_with_color(base: GizmoStyle, color: Color) -> GizmoStyle {
    base.with_color(color)
}

pub(crate) fn style_with_line_width(base: GizmoStyle, line_width_px: f32) -> GizmoStyle {
    base.with_line_width(line_width_px)
}

pub(crate) fn style_with_depth_mode(base: GizmoStyle, depth_mode: GizmoDepthMode) -> GizmoStyle {
    base.with_depth_mode(depth_mode)
}

pub(crate) fn style_with_line_style(base: GizmoStyle, line_style: GizmoLineStyle) -> GizmoStyle {
    base.with_line_style(line_style)
}

pub(crate) fn style_with_join(base: GizmoStyle, join: GizmoLineJoin) -> GizmoStyle {
    base.with_join(join)
}

pub(crate) fn style_with_cap(base: GizmoStyle, cap: GizmoCap) -> GizmoStyle {
    base.with_cap(cap)
}

pub(crate) fn style_with_dash_period(base: GizmoStyle, dash_period_px: f32) -> GizmoStyle {
    base.with_dash_period(dash_period_px)
}

pub(crate) fn style_with_duration(base: GizmoStyle, duration_secs: f32) -> GizmoStyle {
    base.with_duration(duration_secs)
}

pub(crate) fn style_with_group(base: GizmoStyle, group: GizmoGroup) -> GizmoStyle {
    base.with_group(group)
}

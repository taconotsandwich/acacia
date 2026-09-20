use crate::WindowState;

impl WindowState {
    /// Translate logical content coordinates between windows on the same desktop.
    /// Returns `None` if the compositor does not expose either window's origin.
    pub fn point_to(&self, target: &Self, point: [f32; 2]) -> Option<[f32; 2]> {
        if !point.into_iter().all(f32::is_finite) {
            return None;
        }
        if self.id == target.id {
            return Some(point);
        }
        let source_origin = self.desktop_origin?;
        let target_origin = target.desktop_origin?;
        if !self.scale_factor.is_finite()
            || !target.scale_factor.is_finite()
            || self.scale_factor <= 0.0
            || target.scale_factor <= 0.0
        {
            return None;
        }
        Some(std::array::from_fn(|axis| {
            ((source_origin[axis] as f64 + point[axis] as f64 * self.scale_factor
                - target_origin[axis] as f64)
                / target.scale_factor) as f32
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WindowId;

    #[test]
    fn translates_across_window_origins_and_display_scales() {
        let source = WindowState {
            id: WindowId(1),
            desktop_origin: Some([-800, 400]),
            scale_factor: 2.0,
            ..Default::default()
        };
        let target = WindowState {
            desktop_origin: Some([200, 100]),
            scale_factor: 1.25,
            ..Default::default()
        };
        assert_eq!(
            source.point_to(&target, [600.0, 100.0]),
            Some([160.0, 400.0])
        );
        assert_eq!(
            target.point_to(&source, [160.0, 400.0]),
            Some([600.0, 100.0])
        );
    }

    #[test]
    fn unavailable_desktop_coordinates_never_become_zero_offsets() {
        let source = WindowState {
            id: WindowId(1),
            ..Default::default()
        };
        let target = WindowState::default();
        assert_eq!(source.point_to(&target, [10.0, 20.0]), None);
        assert_eq!(source.point_to(&source, [10.0, 20.0]), Some([10.0, 20.0]));
        assert_eq!(source.point_to(&source, [f32::NAN, 0.0]), None);
    }
}

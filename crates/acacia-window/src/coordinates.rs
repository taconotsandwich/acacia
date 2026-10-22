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
#[path = "tests/coordinates/mod.rs"]
mod tests;

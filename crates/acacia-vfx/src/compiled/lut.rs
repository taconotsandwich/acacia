use acacia_core::Vector4;
use acacia_curve::Curve;

use crate::value::ValueType;

// ---------------------------------------------------------------------------
// Curve lookup tables
// ---------------------------------------------------------------------------

/// Taps per baked curve. Both backends sample curves through these tables (the
/// GPU from a texture), so a curve evaluates the same on either.
pub(crate) const LUT_WIDTH: usize = 64;

/// One baked curve: [`LUT_WIDTH`] evenly spaced samples over `[0, 1]`, each a
/// `Vector4` (scalars use `x`, vectors their leading components).
pub(crate) type LutRow = [Vector4; LUT_WIDTH];

/// Every curve and gradient an effect authors, baked into rows.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct LutAtlas {
    rows: Vec<LutRow>,
}

impl LutAtlas {
    /// Bake a curve and return its row.
    pub(crate) fn add_curve<T: ValueType>(&mut self, curve: &Curve<T>) -> u32 {
        self.add_row(|x| Vector4::from_array(curve.sample(x).to_array()))
    }

    /// Bake a gradient and return its row.
    pub(crate) fn add_gradient(&mut self, gradient: &Curve<Vector4>) -> u32 {
        self.add_row(|x| gradient.sample(x))
    }

    fn add_row(&mut self, sample: impl Fn(f32) -> Vector4) -> u32 {
        let last = (LUT_WIDTH - 1) as f32;
        let row = std::array::from_fn(|tap| sample(tap as f32 / last));
        self.rows.push(row);
        (self.rows.len() - 1) as u32
    }

    /// Sample `row` at `x` (clamped to `[0, 1]`), interpolating linearly
    /// between the two nearest taps. A row that does not exist reads zero.
    pub(crate) fn sample(&self, row: u32, x: f32) -> Vector4 {
        let Some(row) = self.rows.get(row as usize) else {
            return Vector4::ZERO;
        };
        let x = if x.is_finite() { x.clamp(0.0, 1.0) } else { 0.0 };
        let f = x * (LUT_WIDTH - 1) as f32;
        let lo = f.floor();
        let hi = (lo + 1.0).min((LUT_WIDTH - 1) as f32);
        row[lo as usize].lerp(row[hi as usize], f - lo)
    }

    /// The largest absolute component value in `row`'s first `components`
    /// lanes, for conservative bounds.
    pub(crate) fn max_abs(&self, row: u32, components: usize) -> f32 {
        self.rows.get(row as usize).map_or(0.0, |row| {
            row.iter()
                .flat_map(|tap| tap.to_array().into_iter().take(components))
                .fold(0.0f32, |acc, value| acc.max(value.abs()))
        })
    }

    /// Every baked row (uploaded to the GPU as an `Rgba32Float` texture).
    #[allow(dead_code)]
    pub(crate) fn rows(&self) -> &[LutRow] {
        &self.rows
    }
}

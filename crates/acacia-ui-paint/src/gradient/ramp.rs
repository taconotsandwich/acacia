//! Rasterizing a gradient into texels, and the store those texels live in.
//!
//! A gradient is drawn by sampling a one-dimensional ramp of its colours, so
//! every gradient in a frame needs the same thing: a fixed row of texels, and a
//! row index to find it by. Both come from here. The store holds one row per
//! distinct stop list, which is what makes an expensive-looking primitive cheap
//! -- a fifty-stop gradient costs exactly the texels a two-stop one does, and a
//! gradient repeated across a list costs them once.

use std::collections::HashMap;

use acacia_ecs::Resource;

use super::{GradientRampKey, NormalizedGradient, NormalizedStop};

/// Texels a single ramp is rasterized into.
///
/// The whole colour line is resolved at this resolution whatever the element's
/// size, which is what lets the ramp be shared: nothing about a row depends on
/// the box it will be painted into.
pub const RAMP_WIDTH: u32 = 256;

const RAMP_BYTES: usize = RAMP_WIDTH as usize * 4;

/// Every gradient ramp the UI has rasterized, as one texture's worth of texels.
///
/// Rows are handed out in allocation order and never move, so a row index taken
/// in one frame is still that gradient's row in the next. The store grows by
/// doubling; growth keeps the rows already rasterized, because extending the
/// texel buffer leaves everything before the new end exactly where it was.
///
/// Nothing is evicted. A ramp is a kilobyte, the set of distinct gradients a
/// document draws is bounded by the document, and eviction would mean deciding
/// when a row index another frame is still holding stops being valid.
pub struct UiGradientRamps {
    rows: HashMap<GradientRampKey, u32>,
    texels: Vec<u8>,
    height: u32,
    revision: u64,
}

impl Resource for UiGradientRamps {}

impl UiGradientRamps {
    pub fn new() -> Self {
        Self {
            rows: HashMap::new(),
            texels: Vec::new(),
            height: 0,
            revision: 0,
        }
    }

    /// The row `gradient`'s ramp occupies, rasterizing it on first sight.
    ///
    /// Two gradients with the same stops answer with the same row however their
    /// colour lines run, because that is all a ramp records.
    pub fn row(&mut self, gradient: &NormalizedGradient) -> u32 {
        let key = gradient.ramp_key();
        if let Some(&row) = self.rows.get(&key) {
            return row;
        }
        let row = self.rows.len() as u32;
        self.reserve(row + 1);
        let start = row as usize * RAMP_BYTES;
        rasterize(
            gradient.stops(),
            &mut self.texels[start..start + RAMP_BYTES],
        );
        self.rows.insert(key, row);
        self.revision += 1;
        row
    }

    /// How many rows hold a ramp.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether no gradient has been rasterized yet.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Rows the texture holds, occupied or not.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The whole store as `RAMP_WIDTH` by [`UiGradientRamps::height`] RGBA8
    /// texels with sRGB-encoded RGB and linear alpha, row-major. Rows past the
    /// occupied ones are transparent.
    pub fn texels(&self) -> &[u8] {
        &self.texels
    }

    /// How many rows have been rasterized since the store was empty.
    ///
    /// Rows never change once written, so this only ever counts up, and a
    /// resident copy of the store is current exactly when it was uploaded at
    /// the same revision.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn reserve(&mut self, rows: u32) {
        if self.height >= rows {
            return;
        }
        let mut height = self.height.max(1);
        while height < rows {
            height *= 2;
        }
        self.height = height;
        self.texels.resize(height as usize * RAMP_BYTES, 0);
    }
}

impl Default for UiGradientRamps {
    fn default() -> Self {
        Self::new()
    }
}

/// Write `stops` across `out` as `RAMP_WIDTH` RGBA8 texels.
///
/// Each texel samples the linear color line at its center, then stores encoded
/// RGB for precision. Alpha remains linear.
fn rasterize(stops: &[NormalizedStop], out: &mut [u8]) {
    for (texel, bytes) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let along = (texel as f32 + 0.5) / RAMP_WIDTH as f32;
        for (byte, channel) in bytes
            .iter_mut()
            .zip(crate::color::linear_to_srgb(sample(stops, along)))
        {
            *byte = (channel * 255.0 + 0.5) as u8;
        }
    }
}

/// The colour `along` the line, between the two stops that surround it.
///
/// Normalization leaves a stop at each end, so there is always a stop at or
/// before any position on the line; where two stops share a position the one
/// after it wins, which is what makes a hard edge hard.
pub(super) fn sample(stops: &[NormalizedStop], along: f32) -> [f32; 4] {
    let next = stops.partition_point(|stop| stop.position <= along);
    let Some(before) = next.checked_sub(1).and_then(|index| stops.get(index)) else {
        return stops.first().map_or([0.0; 4], |stop| stop.color);
    };
    let Some(after) = stops.get(next) else {
        return before.color;
    };
    let fraction = (along - before.position) / (after.position - before.position);
    let mut color = [0.0; 4];
    for (channel, value) in color.iter_mut().enumerate() {
        *value = before.color[channel] + (after.color[channel] - before.color[channel]) * fraction;
    }
    color
}

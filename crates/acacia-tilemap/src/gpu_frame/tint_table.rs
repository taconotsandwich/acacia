//! The tint table a tilemap's draw reads: one linear RGBA color per `u8`
//! cell tint index, each the palette color times the layer color.
//!
//! The table always holds 256 entries, so the shader indexes it with no
//! bounds check: an index past the palette's end, like index 0 of an empty
//! palette, reads the layer color alone. Colors are decoded to linear on
//! the CPU, once per change, as the sprite shader decodes its tint.

use acacia_core::Color;
use acacia_core::engine::ToGlam;
use glam::Vec4;

use crate::tilemap::Tilemap2D;

/// Entries in a tint table: one per `u8` cell tint index.
const TINT_TABLE_LEN: usize = u8::MAX as usize + 1;

/// A tilemap's tint table and the color and palette it was built from.
pub(super) struct TilemapTintTable {
    source: Option<(Color, Vec<Color>)>,
    entries: Vec<[f32; 4]>,
}

impl TilemapTintTable {
    pub(super) fn new() -> Self {
        Self {
            source: None,
            entries: vec![[1.0; 4]; TINT_TABLE_LEN],
        }
    }

    /// Rebuild the table from `tilemap`'s layer color and tint palette.
    /// Returns whether it changed since the last sync; the first sync
    /// always changes it.
    pub(super) fn sync(&mut self, tilemap: &Tilemap2D) -> bool {
        let (color, palette) = (tilemap.color(), tilemap.tint_palette());
        if self
            .source
            .as_ref()
            .is_some_and(|(source_color, source_palette)| *source_color == color && source_palette == palette)
        {
            return false;
        }
        let layer = color.to_linear();
        for (index, entry) in self.entries.iter_mut().enumerate() {
            let tint = palette.get(index).map_or(Vec4::ONE, |tint| tint.to_linear().to_glam());
            *entry = (tint * layer.to_glam()).to_array();
        }
        self.source = Some((color, palette.to_vec()));
        true
    }

    pub(super) fn entries(&self) -> &[[f32; 4]] {
        &self.entries
    }
}

#[cfg(test)]
#[path = "../tests/gpu_frame/tint_table/mod.rs"]
mod tests;

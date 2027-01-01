//! Tinting a `Tilemap2D`: each cell's index into the layer's tint palette,
//! the palette itself and the layer color every tile multiplies by.
//!
//! A cell's color is its tile's texel times its palette color times the
//! layer color, multiplied in linear light like a sprite's tint. Index 0 is
//! white, the untinted tile, so a palette's first color must be white, and
//! every index past the palette's end draws white too.

use acacia_core::{Color, Vector2Int};

use super::Tilemap2D;

/// Colors a tint palette holds at most: one per `u8` cell tint index.
const TINT_PALETTE_CAPACITY: usize = u8::MAX as usize + 1;

/// A tint the tilemap refuses, leaving its palette and color unchanged.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum TilemapTintError {
    /// The palette holds more colors than a cell's `u8` tint can index.
    #[error("a tint palette holds at most 256 colors, not {0}")]
    TooManyColors(usize),
    /// Tint index 0 is the untinted tile, so the palette starts with white.
    #[error("a tint palette starts with white, not {0:?}")]
    FirstColorNotWhite(Color),
}

impl TilemapTintError {
    /// Refuse a palette of more than 256 colors or one that does not start
    /// with white.
    pub(crate) fn check_palette(palette: &[Color]) -> Result<(), Self> {
        if palette.len() > TINT_PALETTE_CAPACITY {
            return Err(Self::TooManyColors(palette.len()));
        }
        if let Some(&first) = palette.first()
            && first != Color::WHITE
        {
            return Err(Self::FirstColorNotWhite(first));
        }
        Ok(())
    }
}

impl Tilemap2D {
    /// The tint palette index of the tile at `cell`; 0 for an empty cell or
    /// one outside the bounds.
    pub fn get_tint(&self, cell: Vector2Int) -> u8 {
        self.get_tile(cell).tint()
    }

    /// Draw the tile at `cell` with tint palette index `tint`. An empty cell
    /// holds no tile to tint, so it is left unchanged. Only the cell's row
    /// redraws: the tint changes neither colliders nor navigation.
    pub fn set_tint(&mut self, cell: Vector2Int, tint: u8) {
        let tile = self.get_tile(cell);
        if tile.is_empty() || tile.tint() == tint {
            return;
        }
        // An occupied cell lies inside the bounds, so the write never grows
        // them and cannot fail.
        if self.cells.set_tile(cell, tile.with_tint(tint)) != Ok(true) {
            return;
        }
        self.bump_revision();
        #[cfg(feature = "render")]
        {
            use acacia_core::engine::ToGlam;

            let local = (cell.to_glam() - self.cell_bounds().min().to_glam()).as_uvec2();
            self.render_rows.mark(local.y, self.revision);
        }
    }

    /// The colors a cell's tint indexes, index 0 first. It holds at most 256
    /// colors and starts with white; every index past its end draws white.
    pub fn tint_palette(&self) -> &[Color] {
        &self.tint_palette
    }

    /// Replace the tint palette. Fails, leaving it unchanged, for more than
    /// 256 colors or a first color other than white.
    pub fn set_tint_palette(&mut self, palette: &[Color]) -> Result<(), TilemapTintError> {
        TilemapTintError::check_palette(palette)?;
        if self.tint_palette != palette {
            self.tint_palette = palette.to_vec();
            self.bump_revision();
        }
        Ok(())
    }

    pub fn with_tint_palette(mut self, palette: &[Color]) -> Result<Self, TilemapTintError> {
        self.set_tint_palette(palette)?;
        Ok(self)
    }

    /// The layer's sRGB color: every tile's color multiplies by it, alpha
    /// included. White, the default, leaves the tiles as drawn.
    pub fn color(&self) -> Color {
        self.color
    }

    /// Set the layer color.
    pub fn set_color(&mut self, color: Color) {
        if self.color != color {
            self.color = color;
            self.bump_revision();
        }
    }

    pub fn with_color(mut self, color: Color) -> Self {
        self.set_color(color);
        self
    }
}

#[cfg(test)]
#[path = "../tests/tilemap/tint/mod.rs"]
mod tests;

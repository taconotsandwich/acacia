//! The shaped text of each `TextRenderer`, kept from one frame to the next.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::Resource;
use acacia_text::{Font, FontSystem, PreparedText, ShapedText, TextShaper};

/// Everything shaping a `TextRenderer` reads: two texts of equal sources shape the same.
pub(super) struct ShapeSource<'a> {
    pub text: &'a str,
    /// The loaded font asset, or `None` for the font system's fallback family.
    pub font: Option<&'a Arc<Font>>,
    pub font_size: f32,
    /// The width lines wrap at, in text pixels.
    pub width: f32,
}

struct KeptShape {
    text: String,
    font: Option<Arc<Font>>,
    font_size: u32,
    width: u32,
    fonts_revision: u64,
    shaped: ShapedText,
    frame: u64,
}

impl KeptShape {
    fn is_of(&self, source: &ShapeSource<'_>, fonts_revision: u64) -> bool {
        let same_font = match (&self.font, source.font) {
            (Some(kept), Some(font)) => Arc::ptr_eq(kept, font),
            (None, None) => true,
            _ => false,
        };
        same_font
            && self.fonts_revision == fonts_revision
            && self.font_size == source.font_size.to_bits()
            && self.width == source.width.to_bits()
            && self.text == source.text
    }
}

/// The shaped text of every `TextRenderer` the last prepared frame showed, by entity. A text
/// is shaped again only when its [`ShapeSource`] or the fonts of the [`FontSystem`] changed;
/// a text a frame does not show is dropped at that frame's end.
#[derive(Default)]
pub(crate) struct WorldTextShapes {
    kept: HashMap<Entity, KeptShape>,
    frame: u64,
    #[cfg(test)]
    shapings: u64,
}

impl Resource for WorldTextShapes {}

impl WorldTextShapes {
    /// Starts a frame: every text it shows is asked for with [`Self::shape`] before
    /// [`Self::end_frame`].
    pub(super) fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
    }

    /// The shaped text of `entity` for `source`, shaped now unless it is kept.
    pub(super) fn shape(
        &mut self,
        entity: Entity,
        source: &ShapeSource<'_>,
        fonts: &mut FontSystem,
    ) -> &mut ShapedText {
        let fonts_revision = fonts.revision();
        let kept = match self.kept.entry(entity) {
            Entry::Occupied(entry) if entry.get().is_of(source, fonts_revision) => entry.into_mut(),
            entry => {
                #[cfg(test)]
                {
                    self.shapings += 1;
                }
                let mut shaper = TextShaper::new(fonts, source.font_size, source.font_size * 1.2);
                let shaped = shaper.shape(
                    fonts,
                    &PreparedText::verbatim(source.text),
                    source
                        .font
                        .map(|font| acacia_text::engine::font_text_attributes(font))
                        .unwrap_or_default(),
                    source.width,
                );
                let shape = KeptShape {
                    text: source.text.to_owned(),
                    font: source.font.cloned(),
                    font_size: source.font_size.to_bits(),
                    width: source.width.to_bits(),
                    fonts_revision,
                    shaped,
                    frame: self.frame,
                };
                match entry {
                    Entry::Occupied(mut entry) => {
                        entry.insert(shape);
                        entry.into_mut()
                    }
                    Entry::Vacant(entry) => entry.insert(shape),
                }
            }
        };
        kept.frame = self.frame;
        &mut kept.shaped
    }

    /// The shaped text this frame asked for with [`Self::shape`].
    pub(super) fn shaped_mut(&mut self, entity: Entity) -> Option<&mut ShapedText> {
        self.kept.get_mut(&entity).map(|kept| &mut kept.shaped)
    }

    /// Drops the shape of every text this frame did not ask for.
    pub(super) fn end_frame(&mut self) {
        let frame = self.frame;
        self.kept.retain(|_, kept| kept.frame == frame);
    }

    /// How many texts were shaped since the resource was made.
    #[cfg(test)]
    pub(crate) fn shapings(&self) -> u64 {
        self.shapings
    }

    /// How many shaped texts are kept.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.kept.len()
    }
}

#[cfg(test)]
#[path = "../tests/world_text/shapes.rs"]
mod tests;

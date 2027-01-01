use acacia_ecs::{Resource, World};
use cosmic_text::{CacheKey, CacheKeyFlags, SwashContent, SwashImage};
use hashbrown::HashMap;
use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Angle, Format, Mask, Origin, Stroke, Transform, Vector};

mod embolden;
mod placement;
mod sdf;

pub use placement::{populate_glyph_atlas, refresh_glyph_uvs};
pub use sdf::{SDF_CANONICAL_RASTER_SIZE, SDF_PX_RANGE, SDF_SPREAD};

use crate::error::TextError;
use crate::font_system::FontSystem;
use crate::shelf_packer::ShelfPacker;

const INITIAL_SIZE: u32 = 1024;
const MAX_SIZE: u32 = 4096;
const PADDING: u32 = 1;

/// How a glyph's bitmap is rasterized into the shared [`GlyphAtlas`].
#[repr(u8)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum GlyphRasterMode {
    /// Antialiased pixel-grid alpha coverage bitmap.
    #[default]
    Smooth = 0,
    /// Single-channel signed distance field at [`SDF_CANONICAL_RASTER_SIZE`].
    Sdf = 1,
    /// Unhinted 1-bit (`0` or `255`) binary pixel-art coverage mask.
    Pixel = 2,
}

/// Identity of one rasterized glyph bitmap.
///
/// The size in the key is the *physical* raster size -- the logical CSS font
/// size multiplied by the target window's scale factor -- so the same authored
/// `font-size` on a 1x and a 2x window keeps two entries, and a 2x window
/// really does get twice the pixels instead of an upscaled 1x bitmap.
///
/// The weight and the rasterizer flags are here for the same reason: both
/// change the bitmap the rasterizer draws from one face at one size -- a
/// variable face is instanced to the weight, and a synthesized slant skews the
/// outline -- so without them upright and slanted text set in one face would
/// share a single entry and paint identically.
///
/// A stroked glyph is a different bitmap again -- the band a pen of the stroke
/// width draws along the outline -- so the stroke width is in the key too, and
/// a glyph painted with `-webkit-text-stroke` holds two entries: its fill and its
/// stroke.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GlyphKey {
    pub font_id: cosmic_text::fontdb::ID,
    pub glyph_id: u16,
    /// Physical raster size in tenths of a pixel.
    pub raster_size_tenths: u16,
    pub font_weight: cosmic_text::fontdb::Weight,
    pub flags: cosmic_text::CacheKeyFlags,
    /// Physical stroke width in tenths of a pixel; zero is the filled glyph.
    pub stroke_tenths: u16,
    /// How this entry's mask is rasterized (smooth coverage, SDF, or 1-bit pixel).
    pub raster_mode: GlyphRasterMode,
}

impl GlyphKey {
    /// `font_size` is logical CSS pixels; `target_scale` is physical pixels per
    /// logical pixel for the window this text paints into. `font_weight` and
    /// `flags` are the rasterizer's own, carried through from shaping.
    pub fn new(
        font_id: cosmic_text::fontdb::ID,
        glyph_id: u16,
        font_size: f32,
        target_scale: f32,
        font_weight: cosmic_text::fontdb::Weight,
        flags: cosmic_text::CacheKeyFlags,
    ) -> Self {
        Self {
            font_id,
            glyph_id,
            raster_size_tenths: (font_size * target_scale * 10.0) as u16,
            font_weight,
            flags,
            stroke_tenths: 0,
            raster_mode: GlyphRasterMode::Smooth,
        }
    }

    /// Key the same glyph as a resolution-independent SDF at the canonical
    /// SDF raster height without pixel-grid hinting.
    pub fn sdf(self) -> Self {
        Self {
            raster_size_tenths: (SDF_CANONICAL_RASTER_SIZE * 10.0) as u16,
            flags: self.flags | CacheKeyFlags::DISABLE_HINTING,
            raster_mode: GlyphRasterMode::Sdf,
            ..self
        }
    }

    /// Key the same glyph as an unhinted 1-bit binary pixel-art mask.
    pub fn pixel(self) -> Self {
        Self {
            flags: self.flags | CacheKeyFlags::DISABLE_HINTING,
            raster_mode: GlyphRasterMode::Pixel,
            ..self
        }
    }

    /// The same glyph stroked along its outline by a pen `width_physical`
    /// physical pixels wide, rather than filled.
    pub fn stroked(self, width_physical: f32) -> Self {
        Self {
            stroke_tenths: (width_physical * 10.0).round() as u16,
            ..self
        }
    }

    /// Physical size the bitmap under this key is rasterized at.
    pub fn raster_size(&self) -> f32 {
        self.raster_size_tenths as f32 / 10.0
    }

    /// Physical width of the pen the outline is stroked with; zero fills it.
    pub fn stroke_width(&self) -> f32 {
        self.stroke_tenths as f32 / 10.0
    }
}

/// Placement and metrics of one glyph bitmap inside the atlas texture. Every
/// field is in physical raster pixels; callers divide the bearings and the size
/// by the target scale to paint in logical coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AtlasRegion {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub left: i32,
    pub top: i32,
    pub raster_size: f32,
    pub sdf_px_range: f32,
    pub fallback: Option<GlyphFallback>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlyphFallback {
    FontNotdef,
    Synthetic,
}

struct RasterizedGlyph {
    data: Vec<u8>,
    width: u32,
    height: u32,
    left: i32,
    top: i32,
    raster_size: f32,
    sdf_px_range: f32,
    fallback: Option<GlyphFallback>,
}

fn normalize_image(image: SwashImage, raster_size: f32, fallback: Option<GlyphFallback>) -> Option<RasterizedGlyph> {
    let width = image.placement.width;
    let height = image.placement.height;
    let pixels = (width as usize).checked_mul(height as usize)?;
    let data = match image.content {
        SwashContent::Mask => image.data.get(..pixels)?.to_vec(),
        SwashContent::Color => image
            .data
            .get(..pixels.checked_mul(4)?)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|rgba| rgba[3])
            .collect(),
        SwashContent::SubpixelMask => image
            .data
            .get(..pixels.checked_mul(4)?)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|rgb| rgb[0].max(rgb[1]).max(rgb[2]))
            .collect(),
    };
    Some(RasterizedGlyph {
        data,
        width,
        height,
        left: image.placement.left,
        top: image.placement.top,
        raster_size,
        sdf_px_range: 0.0,
        fallback,
    })
}

fn synthetic_missing_glyph(cache_key: cosmic_text::CacheKey) -> RasterizedGlyph {
    let requested_size = f32::from_bits(cache_key.font_size_bits);
    let height = if requested_size.is_finite() {
        requested_size.round().clamp(4.0, 256.0) as u32
    } else {
        16
    };
    let width = ((height as f32 * 0.6).round() as u32).max(4);
    let thickness = (height / 16).clamp(1, 3);
    let mut data = vec![0; (width * height) as usize];
    for y in 0..height {
        for x in 0..width {
            if x < thickness || x >= width - thickness || y < thickness || y >= height - thickness {
                data[(y * width + x) as usize] = u8::MAX;
            }
        }
    }
    RasterizedGlyph {
        data,
        width,
        height,
        left: 0,
        top: (height * 4 / 5) as i32,
        raster_size: requested_size.max(1.0),
        sdf_px_range: 0.0,
        fallback: Some(GlyphFallback::Synthetic),
    }
}

/// Thresholds rasterized glyph coverage bytes at 128 into binary 0 or 255 ink.
fn threshold_binary_coverage(data: &mut [u8]) {
    for coverage in data {
        *coverage = if *coverage >= 128 { u8::MAX } else { 0 };
    }
}

/// Draws one glyph the way Cosmic Text's own swash cache does -- hinted unless
/// asked not to be, at its subpixel bin, instanced to its weight on a variable
/// face, slanted when the face has no slant of its own -- and emboldens it when
/// bold was asked of a face that is neither bold nor able to be instanced to
/// it. Shaping adds the same strength once to each nonzero advance.
///
/// A nonzero `stroke` draws the band a pen that many physical pixels wide
/// traces along the outline instead of filling it. A colour glyph has no
/// outline to stroke apart from the one its plain form has, so a stroke always
/// takes the outline path.
fn render_glyph(
    font_system: &mut cosmic_text::FontSystem,
    context: &mut ScaleContext,
    cache_key: CacheKey,
    stroke: f32,
    mode: GlyphRasterMode,
    fallback: Option<GlyphFallback>,
) -> Option<RasterizedGlyph> {
    let sdf = mode == GlyphRasterMode::Sdf;
    let pixel = mode == GlyphRasterMode::Pixel;
    let face_weight = font_system.db().face(cache_key.font_id)?.weight;
    let font = font_system.get_font(cache_key.font_id, cache_key.font_weight)?;
    let face = font.as_swash();
    let wght = swash::Tag::from_be_bytes(*b"wght");
    let axis = face.variations().find_by_tag(wght);
    let base_size = if sdf {
        SDF_CANONICAL_RASTER_SIZE
    } else {
        f32::from_bits(cache_key.font_size_bits)
    };
    let raster_size = if sdf {
        base_size * sdf::SDF_SUPERSAMPLE as f32
    } else {
        base_size
    };
    let mut builder = context
        .builder(face)
        .size(raster_size)
        .hint(!sdf && !pixel && !cache_key.flags.contains(CacheKeyFlags::DISABLE_HINTING));
    if let Some(axis) = axis {
        let weight = f32::from(cache_key.font_weight.0).clamp(axis.min_value(), axis.max_value());
        builder = builder.normalized_coords(face.variations().normalized_coords([(wght, weight)]));
    }
    let mut scaler = builder.build();
    let offset = if sdf || pixel {
        Vector::ZERO
    } else if cache_key.flags.contains(CacheKeyFlags::PIXEL_FONT) {
        Vector::new(cache_key.x_bin.as_float().round(), cache_key.y_bin.as_float().round())
    } else {
        Vector::new(cache_key.x_bin.as_float(), cache_key.y_bin.as_float())
    };
    let strength = crate::synthesis::bold_strength(face, face_weight.0, cache_key.font_weight.0, raster_size);
    let slant = cache_key
        .flags
        .contains(CacheKeyFlags::FAKE_ITALIC)
        .then(|| Transform::skew(Angle::from_degrees(14.0), Angle::from_degrees(0.0)));
    let effective_stroke = if sdf {
        stroke * sdf::SDF_SUPERSAMPLE as f32
    } else {
        stroke
    };
    if let Some(mut outline) = scaler.scale_outline(cache_key.glyph_id) {
        embolden::embolden(&mut outline, strength);
        if let Some(slant) = slant {
            outline.transform(&slant);
        }
        let mut data = Vec::new();
        let mut mask = Mask::new(outline.path());
        if effective_stroke > 0.0 {
            mask.style(Stroke::new(effective_stroke));
        }
        let placement = mask
            .format(Format::Alpha)
            .origin(Origin::BottomLeft)
            .offset(offset)
            .render_offset(offset)
            .inspect(|format, width, height| data.resize(format.buffer_size(width, height), 0))
            .render_into(&mut data, None);
        if sdf {
            return Some(sdf::mask_to_sdf(
                &data,
                placement.width,
                placement.height,
                placement.left,
                placement.top,
                fallback,
            ));
        }
        if pixel {
            threshold_binary_coverage(&mut data);
        }
        return Some(RasterizedGlyph {
            data,
            width: placement.width,
            height: placement.height,
            left: placement.left,
            top: placement.top,
            raster_size: base_size,
            sdf_px_range: 0.0,
            fallback,
        });
    }
    if stroke == 0.0 {
        let mut fallback_scaler = context.builder(face).size(base_size).build();
        if let Some(image) = Render::new(&[Source::ColorOutline(0), Source::ColorBitmap(StrikeWith::BestFit)])
            .format(Format::Alpha)
            .offset(offset)
            .transform(slant)
            .render(&mut fallback_scaler, cache_key.glyph_id)
        {
            let mut glyph = normalize_image(image, base_size, fallback)?;
            if pixel {
                threshold_binary_coverage(&mut glyph.data);
            }
            return Some(glyph);
        }
    }
    None
}

pub struct GlyphAtlas {
    width: u32,
    height: u32,
    max_size: u32,
    data: Vec<u8>,
    cache: HashMap<GlyphKey, AtlasRegion>,
    failures: HashMap<GlyphKey, TextError>,
    packer: ShelfPacker,
    scale_context: ScaleContext,
    dirty: bool,
    data_revision: u64,
    placement_revision: u64,
    /// A glyph was turned away for want of room since the last frame end.
    turned_away: bool,
    /// The last frame end emptied the atlas, so this frame places the text on
    /// screen in it again.
    refilling: bool,
    /// The text on screen alone fills the atlas, so it keeps what it holds
    /// rather than emptying at every frame end.
    saturated: bool,
}

impl Resource for GlyphAtlas {}

impl GlyphAtlas {
    pub fn new() -> Self {
        Self::sized(INITIAL_SIZE, MAX_SIZE)
    }

    /// A square atlas `size` texels wide that grows up to `max_size`.
    fn sized(size: u32, max_size: u32) -> Self {
        Self {
            width: size,
            height: size,
            max_size,
            data: vec![0u8; (size * size) as usize],
            cache: HashMap::new(),
            failures: HashMap::new(),
            packer: ShelfPacker::new(size, size),
            scale_context: ScaleContext::new(),
            dirty: false,
            data_revision: 0,
            placement_revision: 0,
            turned_away: false,
            refilling: false,
            saturated: false,
        }
    }

    /// The region of `key`, rasterizing and packing it the first time.
    ///
    /// A glyph the atlas has no room for at its largest size is refused with
    /// [`TextError::AtlasFull`] and paints nothing; every region already handed
    /// out stays where it is until [`glyph_atlas_frame_end_system`] empties the
    /// atlas. A glyph larger than the largest atlas is refused for good with
    /// [`TextError::AtlasResizeExceeded`].
    pub fn get_or_insert(
        &mut self,
        font_system: &mut FontSystem,
        key: GlyphKey,
        cache_key: cosmic_text::CacheKey,
    ) -> Result<AtlasRegion, TextError> {
        if let Some(&region) = self.cache.get(&key) {
            return Ok(region);
        }
        let result = match self.failures.get(&key) {
            Some(error) => Err(error.clone()),
            None => {
                let result = self.insert_uncached(font_system, key, cache_key);
                if let Err(error) = &result {
                    if !matches!(error, TextError::AtlasFull { .. }) {
                        tracing::error!(%error, "glyph atlas insertion failed");
                    }
                    self.failures.insert(key, error.clone());
                }
                result
            }
        };
        if matches!(result, Err(TextError::AtlasFull { .. })) {
            self.turned_away = true;
        }
        result
    }

    /// Empties an atlas that turned a glyph away this frame, so the next frame
    /// places only the text it shows. When that text alone filled the atlas
    /// again in the frame since the last clear, the atlas keeps what it holds
    /// and warns once, until a frame turns nothing away.
    fn end_frame(&mut self) {
        let refilling = std::mem::take(&mut self.refilling);
        if !std::mem::take(&mut self.turned_away) {
            self.saturated = false;
            return;
        }
        if refilling || self.saturated {
            if !self.saturated {
                tracing::warn!(
                    width = self.width,
                    height = self.height,
                    "the text on screen fills the glyph atlas; glyphs that do not fit are not drawn"
                );
            }
            self.saturated = true;
            return;
        }
        tracing::info!(
            width = self.width,
            height = self.height,
            "glyph atlas is full; emptying it so the next frame places the text it shows"
        );
        self.data.fill(0);
        self.cache.clear();
        self.failures
            .retain(|_, error| !matches!(error, TextError::AtlasFull { .. }));
        self.packer.reset();
        self.placement_revision = self.placement_revision.wrapping_add(1);
        self.dirty = true;
        self.data_revision = self.data_revision.wrapping_add(1);
        self.refilling = true;
    }

    fn insert_uncached(
        &mut self,
        font_system: &mut FontSystem,
        key: GlyphKey,
        cache_key: cosmic_text::CacheKey,
    ) -> Result<AtlasRegion, TextError> {
        let image = self.rasterize_or_fallback(font_system, key, cache_key);

        let glyph_w = image.width;
        let glyph_h = image.height;

        if glyph_w == 0 || glyph_h == 0 {
            let region = AtlasRegion {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
                left: 0,
                top: 0,
                raster_size: image.raster_size,
                sdf_px_range: image.sdf_px_range,
                fallback: image.fallback,
            };
            self.cache.insert(key, region);
            return Ok(region);
        }

        // Linear sampling must see transparent pixels on every side, even for
        // the first packed glyph. Otherwise moving to/from the texture border
        // during growth changes edge coverage through clamp-to-edge sampling.
        let padded_w = glyph_w + PADDING * 2;
        let padded_h = glyph_h + PADDING * 2;

        if padded_w > self.max_size || padded_h > self.max_size {
            return Err(TextError::AtlasResizeExceeded { max: self.max_size });
        }
        let packed = loop {
            if let Some(packed) = self.packer.pack(padded_w, padded_h) {
                break packed;
            }
            self.try_grow()?;
        };

        let x = packed.x + PADDING;
        let y = packed.y + PADDING;
        self.blit_glyph(&image.data, glyph_w, glyph_h, x, y);

        let region = AtlasRegion {
            x: x as u16,
            y: y as u16,
            width: glyph_w as u16,
            height: glyph_h as u16,
            left: image.left,
            top: image.top,
            raster_size: image.raster_size,
            sdf_px_range: image.sdf_px_range,
            fallback: image.fallback,
        };
        self.cache.insert(key, region);
        self.dirty = true;
        self.data_revision = self.data_revision.wrapping_add(1);

        Ok(region)
    }

    fn rasterize_or_fallback(
        &mut self,
        font_system: &mut FontSystem,
        key: GlyphKey,
        cache_key: cosmic_text::CacheKey,
    ) -> RasterizedGlyph {
        let stroke = key.stroke_width();
        if let Some(image) = render_glyph(
            font_system.inner_mut(),
            &mut self.scale_context,
            cache_key,
            stroke,
            key.raster_mode,
            None,
        ) {
            return image;
        }

        let failure = TextError::RasterizeFailed {
            glyph_id: key.glyph_id,
            font_id: key.font_id,
        };
        if cache_key.glyph_id != 0 {
            let mut notdef_key = cache_key;
            notdef_key.glyph_id = 0;
            if let Some(image) = render_glyph(
                font_system.inner_mut(),
                &mut self.scale_context,
                notdef_key,
                stroke,
                key.raster_mode,
                Some(GlyphFallback::FontNotdef),
            )
            .filter(|image| image.width > 0 && image.height > 0)
            {
                tracing::warn!(
                    %failure,
                    "rendering the font's missing-glyph symbol instead"
                );
                return image;
            }
        }

        tracing::warn!(
            %failure,
            "font missing-glyph rasterization also failed; rendering the built-in missing-glyph box"
        );
        synthetic_missing_glyph(cache_key)
    }

    fn blit_glyph(&mut self, src: &[u8], src_w: u32, src_h: u32, dst_x: u32, dst_y: u32) {
        for row in 0..src_h {
            let src_start = (row * src_w) as usize;
            let src_end = src_start + src_w as usize;
            let dst_start = ((dst_y + row) * self.width + dst_x) as usize;
            let dst_end = dst_start + src_w as usize;

            if src_end <= src.len() && dst_end <= self.data.len() {
                self.data[dst_start..dst_end].copy_from_slice(&src[src_start..src_end]);
            }
        }
    }

    fn try_grow(&mut self) -> Result<(), TextError> {
        let new_width = (self.width * 2).min(self.max_size);
        let new_height = (self.height * 2).min(self.max_size);

        if new_width == self.width && new_height == self.height {
            return Err(TextError::AtlasFull {
                width: self.width,
                height: self.height,
            });
        }

        tracing::info!(
            "growing glyph atlas from {}x{} to {}x{}",
            self.width,
            self.height,
            new_width,
            new_height
        );

        let old_width = self.width;

        let mut new_data = vec![0u8; (new_width * new_height) as usize];
        let mut new_cache = HashMap::with_capacity(self.cache.len());
        let mut new_packer = ShelfPacker::new(new_width, new_height);

        for (&key, &region) in self.cache.iter() {
            if region.width == 0 && region.height == 0 {
                new_cache.insert(key, region);
                continue;
            }
            let padded_w = region.width as u32 + PADDING * 2;
            let padded_h = region.height as u32 + PADDING * 2;
            let packed = new_packer.pack(padded_w, padded_h).ok_or(TextError::AtlasFull {
                width: new_width,
                height: new_height,
            })?;

            let x = packed.x + PADDING;
            let y = packed.y + PADDING;
            for row in 0..region.height as u32 {
                let src_start = ((region.y as u32 + row) * old_width + region.x as u32) as usize;
                let dst_start = ((y + row) * new_width + x) as usize;
                let len = region.width as usize;
                new_data[dst_start..dst_start + len].copy_from_slice(&self.data[src_start..src_start + len]);
            }

            new_cache.insert(
                key,
                AtlasRegion {
                    x: x as u16,
                    y: y as u16,
                    width: region.width,
                    height: region.height,
                    left: region.left,
                    top: region.top,
                    raster_size: region.raster_size,
                    sdf_px_range: region.sdf_px_range,
                    fallback: region.fallback,
                },
            );
        }

        self.width = new_width;
        self.height = new_height;
        self.data = new_data;
        self.cache = new_cache;
        self.packer = new_packer;
        self.placement_revision = self.placement_revision.wrapping_add(1);
        self.dirty = true;
        self.data_revision = self.data_revision.wrapping_add(1);
        Ok(())
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    /// Changes whenever atlas pixel contents are written or resized.
    pub fn data_revision(&self) -> u64 {
        self.data_revision
    }

    /// Changes whenever growth repacks regions or changes normalized UVs, and
    /// whenever the atlas is emptied. A consumer that sees it change places its
    /// glyphs again with [`Self::get_or_insert`]: after an empty, a lookup finds
    /// none of them.
    pub fn placement_revision(&self) -> u64 {
        self.placement_revision
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn clear_dirty(&mut self) {
        self.dirty = false;
    }

    pub fn lookup(&self, key: &GlyphKey) -> Option<&AtlasRegion> {
        self.cache.get(key)
    }

    pub fn glyph_count(&self) -> usize {
        self.cache.len()
    }
}

impl Default for GlyphAtlas {
    fn default() -> Self {
        Self::new()
    }
}

/// Ends the frame of the [`GlyphAtlas`] resource: an atlas that turned a glyph
/// away because it was full is emptied, so every consumer places the text it
/// shows again in the next frame. It runs once a frame, after the last glyph
/// of the frame is placed and drawn, so no region handed out in a frame moves
/// before that frame is drawn. The plugin that inserts the atlas registers it
/// with `Schedule::add_frame_end_system`.
pub fn glyph_atlas_frame_end_system(world: &mut World) {
    if let Some(mut atlas) = world.get_resource_mut::<GlyphAtlas>() {
        atlas.end_frame();
    }
}

#[cfg(test)]
#[path = "tests/atlas/mod.rs"]
mod tests;

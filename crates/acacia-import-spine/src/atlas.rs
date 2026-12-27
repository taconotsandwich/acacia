//! LibGDX and Spine 4.2 `.atlas` text parser and UV remapper.

use acacia_core::{FilterMode, TextureWrapMode};
use glam::Vec2;

pub const MAX_ATLAS_PAGES: usize = 256;
pub const MAX_ATLAS_REGIONS: usize = 16_384;

/// Pixel format declared on a Spine `.atlas` page header.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum SpineAtlasFormat {
    Alpha,
    Intensity,
    LuminanceAlpha,
    Rgb565,
    Rgba4444,
    Rgb888,
    #[default]
    Rgba8888,
}

/// Texture filter mode declared on a Spine `.atlas` page header.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum SpineAtlasFilter {
    #[default]
    Nearest,
    Linear,
    MipMap,
    MipMapNearestNearest,
    MipMapLinearNearest,
    MipMapNearestLinear,
    MipMapLinearLinear,
}

impl SpineAtlasFilter {
    pub const fn to_filter_mode(self) -> FilterMode {
        match self {
            Self::Nearest | Self::MipMapNearestNearest | Self::MipMapNearestLinear => FilterMode::Nearest,
            Self::Linear | Self::MipMap | Self::MipMapLinearNearest | Self::MipMapLinearLinear => FilterMode::Linear,
        }
    }
}

/// Texture wrap / repeat mode declared on a Spine `.atlas` page header.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum SpineAtlasRepeat {
    #[default]
    None,
    X,
    Y,
    XY,
}

impl SpineAtlasRepeat {
    pub const fn to_wrap_mode(self) -> TextureWrapMode {
        match self {
            Self::None => TextureWrapMode::Clamp,
            Self::X | Self::Y | Self::XY => TextureWrapMode::Repeat,
        }
    }
}

/// One packed texture page in a [`SpineAtlas`].
#[derive(Debug, Clone, PartialEq)]
pub struct SpineAtlasPage {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub format: SpineAtlasFormat,
    pub min_filter: SpineAtlasFilter,
    pub mag_filter: SpineAtlasFilter,
    pub repeat: SpineAtlasRepeat,
    pub premultiplied_alpha: bool,
    pub scale: f32,
}

/// One packed sprite region belonging to a [`SpineAtlasPage`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpineAtlasRegion {
    pub page_index: usize,
    pub name: String,
    /// Top-left pixel X inside the page image.
    pub x: u32,
    /// Top-left pixel Y inside the page image.
    pub y: u32,
    /// Unrotated sprite width in pixels.
    pub width: u32,
    /// Unrotated sprite height in pixels.
    pub height: u32,
    /// Trimmed offset X from original left edge in pixels.
    pub offset_x: i32,
    /// Trimmed offset Y from original bottom edge in pixels.
    pub offset_y: i32,
    /// Original untrimmed sprite width in pixels.
    pub original_width: u32,
    /// Original untrimmed sprite height in pixels.
    pub original_height: u32,
    /// Packed rotation in degrees: `0`, `90`, `180`, or `270`.
    pub degrees: u16,
    /// Optional 9-slice split `[left, right, top, bottom]`.
    pub split: Option<[u32; 4]>,
    /// Optional content padding `[left, right, top, bottom]`.
    pub pad: Option<[u32; 4]>,
    /// Optional frame index (`-1` when unindexed).
    pub index: i32,
}

impl SpineAtlasRegion {
    /// Width of the packed rectangle on the atlas page (swapped for 90/270 degree rotation).
    pub const fn packed_width(&self) -> u32 {
        match self.degrees {
            90 | 270 => self.height,
            _ => self.width,
        }
    }

    /// Height of the packed rectangle on the atlas page (swapped for 90/270 degree rotation).
    pub const fn packed_height(&self) -> u32 {
        match self.degrees {
            90 | 270 => self.width,
            _ => self.height,
        }
    }

    /// Whether this region is rotated or trimmed relative to its original dimensions.
    pub const fn is_rotated_or_trimmed(&self) -> bool {
        self.degrees != 0
            || self.offset_x != 0
            || self.offset_y != 0
            || (self.original_width != 0 && self.width != self.original_width)
            || (self.original_height != 0 && self.height != self.original_height)
    }

    /// Maps original-image-space normalized `[u, v]` coordinates (origin top-left)
    /// onto `[0..1]` UVs within this region's packed rectangle on the atlas page,
    /// matching the `region_bounds` linear remap applied by `SkeletonRenderer`.
    pub fn map_packed_region_uv(&self, local_u: f32, local_v: f32) -> Vec2 {
        let orig_w = self.original_width.max(self.width).max(1) as f32;
        let orig_h = self.original_height.max(self.height).max(1) as f32;
        let w = self.width.max(1) as f32;
        let h = self.height.max(1) as f32;

        // Convert original-image-space local UV to trimmed-region pixel coordinates.
        let top_offset = (orig_h - h - self.offset_y as f32).max(0.0);
        let rel_u = ((local_u * orig_w - self.offset_x as f32) / w).clamp(0.0, 1.0);
        let rel_v = ((local_v * orig_h - top_offset) / h).clamp(0.0, 1.0);

        match self.degrees {
            90 => Vec2::new(1.0 - rel_v, rel_u),
            180 => Vec2::new(1.0 - rel_u, 1.0 - rel_v),
            270 => Vec2::new(rel_v, 1.0 - rel_u),
            _ => Vec2::new(rel_u, rel_v),
        }
    }

    /// Maps region-local normalized `[u, v]` coordinates (origin top-left) onto
    /// normalized page UVs accounting for packed bounds, trim offsets, and rotation.
    pub fn map_uv(&self, local_u: f32, local_v: f32, page_width: u32, page_height: u32) -> Vec2 {
        let pw = page_width.max(1) as f32;
        let ph = page_height.max(1) as f32;
        let packed_uv = self.map_packed_region_uv(local_u, local_v);
        let ax = self.x as f32 + packed_uv.x * (self.packed_width().max(1) as f32);
        let ay = self.y as f32 + packed_uv.y * (self.packed_height().max(1) as f32);
        Vec2::new(ax / pw, ay / ph)
    }
}

/// Parsed Spine 4.2 `.atlas` descriptor holding pages and regions.
#[derive(Debug, Clone, PartialEq)]
pub struct SpineAtlas {
    pub pages: Vec<SpineAtlasPage>,
    pub regions: Vec<SpineAtlasRegion>,
}

impl SpineAtlas {
    /// Looks up the first region matching `name` (unindexed or matching index `-1` first).
    pub fn find_region(&self, name: &str) -> Option<&SpineAtlasRegion> {
        self.regions
            .iter()
            .find(|r| r.name == name && r.index < 0)
            .or_else(|| self.regions.iter().find(|r| r.name == name))
    }

    /// Looks up a region matching both `name` and explicit frame `index`.
    pub fn find_region_indexed(&self, name: &str, index: i32) -> Option<&SpineAtlasRegion> {
        self.regions.iter().find(|r| r.name == name && r.index == index)
    }
}

/// Structured parse failure for a Spine `.atlas` text file.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SpineAtlasError {
    #[error("atlas contains no pages")]
    EmptyAtlas,
    #[error("atlas page count exceeds maximum {MAX_ATLAS_PAGES}")]
    TooManyPages,
    #[error("atlas region count exceeds maximum {MAX_ATLAS_REGIONS}")]
    TooManyRegions,
    #[error("line {line}: key-value entry '{key}' appeared before any page header")]
    UnexpectedProperty { line: usize, key: String },
    #[error("line {line}: invalid value '{value}' for property '{key}'")]
    InvalidPropertyValue { line: usize, key: String, value: String },
    #[error("line {line}: unsupported rotation '{value}'; expected false, true, 0, 90, 180, or 270")]
    InvalidRotation { line: usize, value: String },
    #[error("line {line}: expected {expected} comma-separated integers for '{key}', got '{value}'")]
    InvalidTuple {
        line: usize,
        key: String,
        expected: usize,
        value: String,
    },
    #[error(
        "region '{region}' ({x}, {y}, {packed_width}x{packed_height}) exceeds '{page}' ({page_width}x{page_height})"
    )]
    RegionOutOfPageBounds {
        region: String,
        page: String,
        x: u32,
        y: u32,
        packed_width: u32,
        packed_height: u32,
        page_width: u32,
        page_height: u32,
    },
}

/// Parses a LibGDX / Spine 4.2 `.atlas` text document.
pub fn parse_spine_atlas(text: &str) -> Result<SpineAtlas, SpineAtlasError> {
    let mut pages: Vec<SpineAtlasPage> = Vec::new();
    let mut regions: Vec<SpineAtlasRegion> = Vec::new();
    let mut expect_page = true;
    let mut in_region = false;

    for (line_idx, raw_line) in text.lines().enumerate() {
        let line_no = line_idx + 1;
        let line = raw_line.trim();
        if line.is_empty() {
            if !pages.is_empty() {
                expect_page = true;
                in_region = false;
            }
            continue;
        }

        if expect_page {
            if pages.len() >= MAX_ATLAS_PAGES {
                return Err(SpineAtlasError::TooManyPages);
            }
            pages.push(SpineAtlasPage {
                name: line.to_owned(),
                width: 0,
                height: 0,
                format: SpineAtlasFormat::Rgba8888,
                min_filter: SpineAtlasFilter::Nearest,
                mag_filter: SpineAtlasFilter::Nearest,
                repeat: SpineAtlasRepeat::None,
                premultiplied_alpha: false,
                scale: 1.0,
            });
            expect_page = false;
            in_region = false;
            continue;
        }

        if let Some((raw_key, raw_val)) = line.split_once(':') {
            let key = raw_key.trim();
            let val = raw_val.trim();
            if in_region {
                let region = regions.last_mut().expect("in_region implies non-empty regions");
                apply_region_property(region, key, val, line_no)?;
            } else {
                let page = pages.last_mut().ok_or_else(|| SpineAtlasError::UnexpectedProperty {
                    line: line_no,
                    key: key.to_owned(),
                })?;
                apply_page_property(page, key, val, line_no)?;
            }
        } else {
            if regions.len() >= MAX_ATLAS_REGIONS {
                return Err(SpineAtlasError::TooManyRegions);
            }
            let page_index = pages.len() - 1;
            regions.push(SpineAtlasRegion {
                page_index,
                name: line.to_owned(),
                x: 0,
                y: 0,
                width: 0,
                height: 0,
                offset_x: 0,
                offset_y: 0,
                original_width: 0,
                original_height: 0,
                degrees: 0,
                split: None,
                pad: None,
                index: -1,
            });
            in_region = true;
        }
    }

    if pages.is_empty() {
        return Err(SpineAtlasError::EmptyAtlas);
    }

    for region in &mut regions {
        if region.original_width == 0 {
            region.original_width = region.width;
        }
        if region.original_height == 0 {
            region.original_height = region.height;
        }
        let page = &pages[region.page_index];
        let pw = region.packed_width();
        let ph = region.packed_height();
        let end_x = region.x.checked_add(pw);
        let end_y = region.y.checked_add(ph);
        let x_out = match end_x {
            None => true,
            Some(ex) => page.width > 0 && ex > page.width,
        };
        let y_out = match end_y {
            None => true,
            Some(ey) => page.height > 0 && ey > page.height,
        };
        if x_out || y_out {
            return Err(SpineAtlasError::RegionOutOfPageBounds {
                region: region.name.clone(),
                page: page.name.clone(),
                x: region.x,
                y: region.y,
                packed_width: pw,
                packed_height: ph,
                page_width: page.width,
                page_height: page.height,
            });
        }
    }

    Ok(SpineAtlas { pages, regions })
}

fn apply_page_property(page: &mut SpineAtlasPage, key: &str, val: &str, line: usize) -> Result<(), SpineAtlasError> {
    match key {
        "size" => {
            let [w, h] = parse_u32_tuple::<2>(val, key, line)?;
            page.width = w;
            page.height = h;
        }
        "format" => {
            page.format = parse_format(val, line)?;
        }
        "filter" => {
            let parts: Vec<&str> = val.split(',').map(str::trim).collect();
            if parts.len() != 2 {
                return Err(SpineAtlasError::InvalidPropertyValue {
                    line,
                    key: key.to_owned(),
                    value: val.to_owned(),
                });
            }
            page.min_filter = parse_filter(parts[0], key, line)?;
            page.mag_filter = parse_filter(parts[1], key, line)?;
        }
        "repeat" => {
            page.repeat = match val {
                "none" => SpineAtlasRepeat::None,
                "x" => SpineAtlasRepeat::X,
                "y" => SpineAtlasRepeat::Y,
                "xy" => SpineAtlasRepeat::XY,
                _ => {
                    return Err(SpineAtlasError::InvalidPropertyValue {
                        line,
                        key: key.to_owned(),
                        value: val.to_owned(),
                    });
                }
            };
        }
        "pma" => {
            page.premultiplied_alpha = parse_bool(val, key, line)?;
        }
        "scale" => {
            let scale: f32 = val.parse().map_err(|_| SpineAtlasError::InvalidPropertyValue {
                line,
                key: key.to_owned(),
                value: val.to_owned(),
            })?;
            if !scale.is_finite() || scale <= 0.0 {
                return Err(SpineAtlasError::InvalidPropertyValue {
                    line,
                    key: key.to_owned(),
                    value: val.to_owned(),
                });
            }
            page.scale = scale;
        }
        _ => {}
    }
    Ok(())
}

fn apply_region_property(
    region: &mut SpineAtlasRegion,
    key: &str,
    val: &str,
    line: usize,
) -> Result<(), SpineAtlasError> {
    match key {
        "bounds" => {
            let [x, y, w, h] = parse_u32_tuple::<4>(val, key, line)?;
            region.x = x;
            region.y = y;
            region.width = w;
            region.height = h;
        }
        "xy" => {
            let [x, y] = parse_u32_tuple::<2>(val, key, line)?;
            region.x = x;
            region.y = y;
        }
        "size" => {
            let [w, h] = parse_u32_tuple::<2>(val, key, line)?;
            region.width = w;
            region.height = h;
        }
        "offsets" => {
            let [ox, oy, ow, oh] = parse_i32_tuple::<4>(val, key, line)?;
            if ow < 0 || oh < 0 {
                return Err(SpineAtlasError::InvalidPropertyValue {
                    line,
                    key: key.to_owned(),
                    value: val.to_owned(),
                });
            }
            region.offset_x = ox;
            region.offset_y = oy;
            region.original_width = ow as u32;
            region.original_height = oh as u32;
        }
        "offset" => {
            let [ox, oy] = parse_i32_tuple::<2>(val, key, line)?;
            region.offset_x = ox;
            region.offset_y = oy;
        }
        "orig" => {
            let [ow, oh] = parse_u32_tuple::<2>(val, key, line)?;
            region.original_width = ow;
            region.original_height = oh;
        }
        "rotate" => {
            region.degrees = match val {
                "false" | "0" => 0,
                "true" | "90" => 90,
                "180" => 180,
                "270" => 270,
                _ => {
                    return Err(SpineAtlasError::InvalidRotation {
                        line,
                        value: val.to_owned(),
                    });
                }
            };
        }
        "split" => {
            region.split = Some(parse_u32_tuple::<4>(val, key, line)?);
        }
        "pad" => {
            region.pad = Some(parse_u32_tuple::<4>(val, key, line)?);
        }
        "index" => {
            region.index = val.parse::<i32>().map_err(|_| SpineAtlasError::InvalidPropertyValue {
                line,
                key: key.to_owned(),
                value: val.to_owned(),
            })?;
        }
        _ => {}
    }
    Ok(())
}

fn parse_u32_tuple<const N: usize>(val: &str, key: &str, line: usize) -> Result<[u32; N], SpineAtlasError> {
    let parts: Vec<&str> = val.split(',').map(str::trim).collect();
    if parts.len() != N {
        return Err(SpineAtlasError::InvalidTuple {
            line,
            key: key.to_owned(),
            expected: N,
            value: val.to_owned(),
        });
    }
    let mut out = [0u32; N];
    for (idx, part) in parts.into_iter().enumerate() {
        out[idx] = part.parse::<u32>().map_err(|_| SpineAtlasError::InvalidPropertyValue {
            line,
            key: key.to_owned(),
            value: val.to_owned(),
        })?;
    }
    Ok(out)
}

fn parse_i32_tuple<const N: usize>(val: &str, key: &str, line: usize) -> Result<[i32; N], SpineAtlasError> {
    let parts: Vec<&str> = val.split(',').map(str::trim).collect();
    if parts.len() != N {
        return Err(SpineAtlasError::InvalidTuple {
            line,
            key: key.to_owned(),
            expected: N,
            value: val.to_owned(),
        });
    }
    let mut out = [0i32; N];
    for (idx, part) in parts.into_iter().enumerate() {
        out[idx] = part.parse::<i32>().map_err(|_| SpineAtlasError::InvalidPropertyValue {
            line,
            key: key.to_owned(),
            value: val.to_owned(),
        })?;
    }
    Ok(out)
}

fn parse_bool(val: &str, key: &str, line: usize) -> Result<bool, SpineAtlasError> {
    match val {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(SpineAtlasError::InvalidPropertyValue {
            line,
            key: key.to_owned(),
            value: val.to_owned(),
        }),
    }
}

fn parse_format(val: &str, line: usize) -> Result<SpineAtlasFormat, SpineAtlasError> {
    match val {
        "Alpha" => Ok(SpineAtlasFormat::Alpha),
        "Intensity" => Ok(SpineAtlasFormat::Intensity),
        "LuminanceAlpha" => Ok(SpineAtlasFormat::LuminanceAlpha),
        "RGB565" => Ok(SpineAtlasFormat::Rgb565),
        "RGBA4444" => Ok(SpineAtlasFormat::Rgba4444),
        "RGB888" => Ok(SpineAtlasFormat::Rgb888),
        "RGBA8888" => Ok(SpineAtlasFormat::Rgba8888),
        _ => Err(SpineAtlasError::InvalidPropertyValue {
            line,
            key: "format".to_owned(),
            value: val.to_owned(),
        }),
    }
}

fn parse_filter(val: &str, key: &str, line: usize) -> Result<SpineAtlasFilter, SpineAtlasError> {
    match val {
        "Nearest" => Ok(SpineAtlasFilter::Nearest),
        "Linear" => Ok(SpineAtlasFilter::Linear),
        "MipMap" => Ok(SpineAtlasFilter::MipMap),
        "MipMapNearestNearest" => Ok(SpineAtlasFilter::MipMapNearestNearest),
        "MipMapLinearNearest" => Ok(SpineAtlasFilter::MipMapLinearNearest),
        "MipMapNearestLinear" => Ok(SpineAtlasFilter::MipMapNearestLinear),
        "MipMapLinearLinear" => Ok(SpineAtlasFilter::MipMapLinearLinear),
        _ => Err(SpineAtlasError::InvalidPropertyValue {
            line,
            key: key.to_owned(),
            value: val.to_owned(),
        }),
    }
}

#[cfg(test)]
#[path = "tests/atlas/mod.rs"]
mod tests;

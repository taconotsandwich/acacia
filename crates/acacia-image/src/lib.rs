#![forbid(unsafe_code)]

use acacia_app::{App, Plugin};
use acacia_core::{Asset, Resource};
use acacia_loader::server::AssetServer;
use acacia_loader::{AssetError, AssetLoader, LoadContext};

mod pixel_format;

pub use pixel_format::ImageFormat;

pub const ATEX_MAGIC: &[u8; 4] = b"ATEX";
pub const ATEX_V1: u32 = 1;
const ATEX_HEADER_LEN: usize = 24;

// ---------------------------------------------------------------------------
// Texture
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageMip {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageMipView<'a> {
    pub width: u32,
    pub height: u32,
    pub data: &'a [u8],
}

/// CPU-side image data. GPU upload is deferred to the render graph phase.
#[derive(Clone, Debug)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub format: ImageFormat,
    /// Base mip data. Additional mips are stored in `mips`.
    pub data: Vec<u8>,
    pub mips: Vec<ImageMip>,
}

impl Resource for Texture {}
impl Asset for Texture {
    const TYPE_NAME: &'static str = "acacia.image.texture";
}

impl Texture {
    pub fn pixel_count(&self) -> usize {
        (self.width as usize) * (self.height as usize)
    }

    pub fn expected_data_len(&self) -> usize {
        self.format.data_len_for_extent(self.width, self.height)
    }

    pub fn mip_count(&self) -> u32 {
        1 + self.mips.len() as u32
    }

    pub fn mip_extent(&self, level: u32) -> Option<(u32, u32)> {
        if level >= self.mip_count() {
            return None;
        }
        Some(mip_extent(self.width, self.height, level))
    }

    pub fn mip_level(&self, level: u32) -> Option<ImageMipView<'_>> {
        if level == 0 {
            return Some(ImageMipView {
                width: self.width,
                height: self.height,
                data: &self.data,
            });
        }

        self.mips.get((level - 1) as usize).map(|mip| ImageMipView {
            width: mip.width,
            height: mip.height,
            data: &mip.data,
        })
    }

    pub fn is_data_complete(&self) -> bool {
        if self.width == 0 || self.height == 0 || self.data.len() != self.expected_data_len() {
            return false;
        }

        self.mips.iter().enumerate().all(|(index, mip)| {
            let (expected_width, expected_height) =
                mip_extent(self.width, self.height, (index + 1) as u32);
            mip.width == expected_width
                && mip.height == expected_height
                && mip.data.len() == self.format.data_len_for_extent(mip.width, mip.height)
        })
    }
}

fn mip_extent(width: u32, height: u32, level: u32) -> (u32, u32) {
    let divisor = 1u32.checked_shl(level).unwrap_or(u32::MAX).max(1);
    ((width / divisor).max(1), (height / divisor).max(1))
}

// ---------------------------------------------------------------------------
// ImageLoader
// ---------------------------------------------------------------------------

/// Loads an `Texture` from its content first and its registered extension
/// second. ATEX is self-describing, so bytes carrying the ATEX magic decode as
/// a baked texture whatever the catalog key names them; the extension then
/// selects a decoder for loose source images, which are normalized to RGBA8.
pub struct ImageLoader;

impl AssetLoader for ImageLoader {
    type Asset = Texture;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Texture, AssetError> {
        // A catalog key names the *source* file an importer consumed, not the
        // artifact it produced: an imported texture is keyed `hero.png` and an
        // atlas page `bodies.spriteatlas`, while both hold the ATEX the import
        // pipeline transcoded. Dispatching on that name alone rejects the very
        // bytes a packed build ships, so the container decides first.
        if bytes.starts_with(ATEX_MAGIC) {
            return load_atex(bytes);
        }
        let extension = ctx.extension.clone();
        match extension.as_deref() {
            Some("acaciadata") => load_atex(bytes),
            Some(extension @ ("png" | "jpg" | "jpeg" | "bmp" | "tga" | "gif")) => {
                load_loose(bytes, ctx, extension)
            }
            Some(extension) => Err(AssetError::Deserialize(format!(
                "image extension '.{extension}' has no decoder and the bytes carry no ATEX magic"
            ))),
            None => Err(AssetError::Deserialize(format!(
                "image asset {} has no registered extension",
                ctx.asset_id
            ))),
        }
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata", "png", "jpg", "jpeg", "bmp", "tga", "gif"]
    }
}

/// Decode one exact source-image format to RGBA8 via the `image` crate.
#[cfg(feature = "codecs")]
fn load_loose(
    bytes: &[u8],
    _ctx: &mut LoadContext,
    extension: &str,
) -> Result<Texture, AssetError> {
    let format = match extension {
        "png" => image::ImageFormat::Png,
        "jpg" | "jpeg" => image::ImageFormat::Jpeg,
        "bmp" => image::ImageFormat::Bmp,
        "tga" => image::ImageFormat::Tga,
        "gif" => image::ImageFormat::Gif,
        _ => unreachable!("load dispatch only passes registered source-image extensions"),
    };
    let decoded = image::load_from_memory_with_format(bytes, format)
        .map_err(|e| AssetError::Deserialize(format!("image decode error: {e}")))?;

    let rgba = decoded.to_rgba8();
    let width = rgba.width();
    let height = rgba.height();

    Ok(Texture {
        width,
        height,
        format: ImageFormat::Rgba8,
        data: rgba.into_raw(),
        mips: Vec::new(),
    })
}

/// Codec-less builds (`[build.features].runtime_codecs = false`) only ship the
/// ATEX decode path; a loose source image reaching the loader is a content
/// error, reported with the asset identity instead of a decode failure.
#[cfg(not(feature = "codecs"))]
fn load_loose(
    _bytes: &[u8],
    ctx: &mut LoadContext,
    extension: &str,
) -> Result<Texture, AssetError> {
    Err(AssetError::Deserialize(format!(
        "asset {} (.{extension}) is a source image, but this build was compiled without \
         runtime image codecs ([build.features].runtime_codecs = false); packed builds \
         expect textures transcoded to ATEX by the asset pipeline",
        ctx.asset_id
    )))
}

fn load_atex(bytes: &[u8]) -> Result<Texture, AssetError> {
    if bytes.len() < ATEX_HEADER_LEN {
        return Err(AssetError::Deserialize(
            "ATEX texture header is truncated".to_string(),
        ));
    }
    if &bytes[..ATEX_MAGIC.len()] != ATEX_MAGIC {
        return Err(AssetError::Deserialize(
            "invalid ATEX texture magic".to_string(),
        ));
    }

    let mut offset = 4;
    let version = read_u32(bytes, &mut offset)?;
    if version != ATEX_V1 {
        return Err(AssetError::Deserialize(format!(
            "unsupported ATEX version {version}; expected v1"
        )));
    }

    let width = read_u32(bytes, &mut offset)?;
    let height = read_u32(bytes, &mut offset)?;
    let format_id = read_u32(bytes, &mut offset)?;
    let mip_count = read_u32(bytes, &mut offset)?;
    if width == 0 || height == 0 {
        return Err(AssetError::Deserialize(
            "ATEX texture dimensions must be non-zero".to_string(),
        ));
    }
    if mip_count == 0 {
        return Err(AssetError::Deserialize(
            "ATEX texture must contain at least one mip".to_string(),
        ));
    }

    let format = ImageFormat::from_stable_id(format_id).ok_or_else(|| {
        AssetError::Deserialize(format!("unsupported ATEX texture format {format_id}"))
    })?;

    let mut data = Vec::new();
    let mut mips = Vec::new();
    for level in 0..mip_count {
        let len = read_u32(bytes, &mut offset)? as usize;
        if bytes.len() < offset + len {
            return Err(AssetError::Deserialize(format!(
                "ATEX mip {level} data is truncated"
            )));
        }

        let (mip_width, mip_height) = mip_extent(width, height, level);
        let expected_len = format.data_len_for_extent(mip_width, mip_height);
        if len != expected_len {
            return Err(AssetError::Deserialize(format!(
                "ATEX mip {level} has {len} bytes, expected {expected_len}"
            )));
        }

        let mip_data = bytes[offset..offset + len].to_vec();
        offset += len;
        if level == 0 {
            data = mip_data;
        } else {
            mips.push(ImageMip {
                width: mip_width,
                height: mip_height,
                data: mip_data,
            });
        }
    }

    if offset != bytes.len() {
        return Err(AssetError::Deserialize(
            "ATEX texture contains trailing bytes".to_string(),
        ));
    }

    Ok(Texture {
        width,
        height,
        format,
        data,
        mips,
    })
}

fn read_u32(bytes: &[u8], offset: &mut usize) -> Result<u32, AssetError> {
    if bytes.len() < *offset + 4 {
        return Err(AssetError::Deserialize(
            "ATEX texture header is truncated".to_string(),
        ));
    }
    let value = u32::from_le_bytes(bytes[*offset..*offset + 4].try_into().unwrap());
    *offset += 4;
    Ok(value)
}

// ---------------------------------------------------------------------------
// ImagePlugin
// ---------------------------------------------------------------------------

pub struct ImagePlugin;

impl Plugin for ImagePlugin {
    fn build(&self, app: &mut App) {
        let server = app.world.resource_mut::<AssetServer>();
        server.register_loader(ImageLoader);
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

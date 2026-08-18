use acacia_app::{App, Plugin};
use acacia_core::{Asset, Resource};
use acacia_loader::server::AssetServer;
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use serde::{Deserialize, Serialize};

pub const ATEX_MAGIC: &[u8; 4] = b"ATEX";
pub const ATEX_V1: u32 = 1;
const ATEX_HEADER_LEN: usize = 24;

// ---------------------------------------------------------------------------
// ImageFormat
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageFormat {
    Rgba8,
    Bc7,
    Astc4x4,
    Etc2,
}

impl ImageFormat {
    pub const fn stable_id(self) -> u32 {
        match self {
            ImageFormat::Rgba8 => 0,
            ImageFormat::Bc7 => 1,
            ImageFormat::Astc4x4 => 2,
            ImageFormat::Etc2 => 3,
        }
    }

    pub fn from_stable_id(id: u32) -> Option<Self> {
        match id {
            0 => Some(ImageFormat::Rgba8),
            1 => Some(ImageFormat::Bc7),
            2 => Some(ImageFormat::Astc4x4),
            3 => Some(ImageFormat::Etc2),
            _ => None,
        }
    }

    pub fn block_dimensions(self) -> (u32, u32) {
        match self {
            ImageFormat::Rgba8 => (1, 1),
            ImageFormat::Bc7 | ImageFormat::Astc4x4 | ImageFormat::Etc2 => (4, 4),
        }
    }

    pub fn bytes_per_block(self) -> usize {
        match self {
            ImageFormat::Rgba8 => 4,
            ImageFormat::Bc7 | ImageFormat::Astc4x4 | ImageFormat::Etc2 => 16,
        }
    }

    pub fn blocks_for_extent(self, width: u32, height: u32) -> (u32, u32) {
        let (block_width, block_height) = self.block_dimensions();
        (
            width.max(1).div_ceil(block_width),
            height.max(1).div_ceil(block_height),
        )
    }

    pub fn bytes_per_row(self, width: u32) -> u32 {
        let (blocks_wide, _) = self.blocks_for_extent(width, 1);
        blocks_wide * self.bytes_per_block() as u32
    }

    pub fn rows_per_image(self, height: u32) -> u32 {
        let (_, blocks_high) = self.blocks_for_extent(1, height);
        blocks_high
    }

    pub fn data_len_for_extent(self, width: u32, height: u32) -> usize {
        let (blocks_wide, blocks_high) = self.blocks_for_extent(width, height);
        blocks_wide as usize * blocks_high as usize * self.bytes_per_block()
    }

    /// The block-aligned (physical) extent for a copy/upload of a mip whose
    /// logical size is `width` x `height`. Block-compressed mips smaller than a
    /// block — e.g. the 2x2 and 1x1 levels of a 32x32 BC7 chain — are stored as
    /// one full block, and `wgpu::Queue::write_texture` requires the copy extent
    /// to be block-aligned rather than the logical mip size. For uncompressed
    /// formats (1x1 blocks) this returns the extent unchanged.
    pub fn physical_extent(self, width: u32, height: u32) -> (u32, u32) {
        let (blocks_wide, blocks_high) = self.blocks_for_extent(width, height);
        let (block_width, block_height) = self.block_dimensions();
        (blocks_wide * block_width, blocks_high * block_height)
    }
}

// ---------------------------------------------------------------------------
// Image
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
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub format: ImageFormat,
    /// Base mip data. Additional mips are stored in `mips`.
    pub data: Vec<u8>,
    pub mips: Vec<ImageMip>,
}

impl Resource for Image {}
impl Asset for Image {}

impl Image {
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

/// Loads an `Image` from its content first and its registered extension
/// second. ATEX is self-describing, so bytes carrying the ATEX magic decode as
/// a baked texture whatever the catalog key names them; the extension then
/// selects a decoder for loose source images, which are normalized to RGBA8.
pub struct ImageLoader;

impl AssetLoader for ImageLoader {
    type Asset = Image;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Image, AssetError> {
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
fn load_loose(bytes: &[u8], _ctx: &mut LoadContext, extension: &str) -> Result<Image, AssetError> {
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

    Ok(Image {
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
fn load_loose(_bytes: &[u8], ctx: &mut LoadContext, extension: &str) -> Result<Image, AssetError> {
    Err(AssetError::Deserialize(format!(
        "asset {} (.{extension}) is a source image, but this build was compiled without \
         runtime image codecs ([build.features].runtime_codecs = false); packed builds \
         expect textures transcoded to ATEX by the asset pipeline",
        ctx.asset_id
    )))
}

fn load_atex(bytes: &[u8]) -> Result<Image, AssetError> {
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

    Ok(Image {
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
mod tests {
    use super::*;
    use acacia_core::AssetId;

    #[cfg(feature = "codecs")]
    fn minimal_2x2_png() -> Vec<u8> {
        // A minimal 2x2 red PNG (RGBA).
        // Created programmatically via the image crate.
        let mut buf = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new(std::io::Cursor::new(&mut buf));
        use image::ImageEncoder;
        // 2x2 RGBA red pixels
        let data: [u8; 16] = [
            255, 0, 0, 255, // (0,0) red
            0, 255, 0, 255, // (1,0) green
            0, 0, 255, 255, // (0,1) blue
            255, 255, 0, 255, // (1,1) yellow
        ];
        encoder
            .write_image(&data, 2, 2, image::ExtendedColorType::Rgba8)
            .expect("encode failed");
        buf
    }

    fn load_context(extension: &str) -> LoadContext {
        let mut ctx = LoadContext::new(AssetId::new());
        ctx.extension = Some(extension.to_string());
        ctx
    }

    /// A 2x2 RGBA8 ATEX texture with one extra mip, shaped exactly like a
    /// transcoded import-pipeline artifact.
    fn atex_rgba8_2x2_mips() -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(ATEX_MAGIC);
        bytes.extend_from_slice(&ATEX_V1.to_le_bytes());
        bytes.extend_from_slice(&2u32.to_le_bytes());
        bytes.extend_from_slice(&2u32.to_le_bytes());
        bytes.extend_from_slice(&ImageFormat::Rgba8.stable_id().to_le_bytes());
        bytes.extend_from_slice(&2u32.to_le_bytes());
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&[255u8; 16]);
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(&[128u8; 4]);
        bytes
    }

    #[cfg(not(feature = "codecs"))]
    #[test]
    fn codec_less_loose_load_reports_the_asset_and_the_missing_codecs() {
        let loader = ImageLoader;
        let id = AssetId::new();
        let mut ctx = LoadContext::new(id);
        ctx.extension = Some("png".to_string());
        // A PNG signature so the bytes are unambiguously a loose source image.
        let err = loader
            .load(b"\x89PNG\r\n\x1a\n", &mut ctx)
            .expect_err("codec-less builds must reject loose images");
        let message = err.to_string();
        assert!(message.contains(&id.to_string()), "{message}");
        assert!(message.contains("runtime_codecs"), "{message}");
        assert!(message.contains("ATEX"), "{message}");
    }

    #[cfg(feature = "codecs")]
    #[test]
    fn image_loader_decodes_png() {
        let png_bytes = minimal_2x2_png();
        let loader = ImageLoader;
        let mut ctx = load_context("png");
        let img = loader.load(&png_bytes, &mut ctx).expect("should decode");
        assert_eq!(img.width, 2);
        assert_eq!(img.height, 2);
        assert_eq!(img.format, ImageFormat::Rgba8);
        assert_eq!(img.data.len(), 16); // 2*2*4
        assert_eq!(img.mip_count(), 1);
        assert!(img.is_data_complete());
    }

    #[test]
    fn physical_extent_block_aligns_compressed_mips() {
        // Uncompressed (1x1 blocks): identity.
        assert_eq!(ImageFormat::Rgba8.physical_extent(32, 32), (32, 32));
        assert_eq!(ImageFormat::Rgba8.physical_extent(2, 1), (2, 1));

        // BC7 (4x4 blocks): aligned mips stay put; sub-block mips round up to
        // one full block so wgpu accepts the copy extent.
        assert_eq!(ImageFormat::Bc7.physical_extent(32, 32), (32, 32));
        assert_eq!(ImageFormat::Bc7.physical_extent(8, 8), (8, 8));
        assert_eq!(ImageFormat::Bc7.physical_extent(2, 2), (4, 4));
        assert_eq!(ImageFormat::Bc7.physical_extent(1, 1), (4, 4));
        // Non-power-of-two rounds up to whole blocks.
        assert_eq!(ImageFormat::Bc7.physical_extent(30, 30), (32, 32));
    }

    #[cfg(feature = "codecs")]
    #[test]
    fn image_loader_rejects_corrupt_data() {
        let loader = ImageLoader;
        let mut ctx = load_context("png");
        let result = loader.load(&[0xFF, 0xFE, 0x00], &mut ctx);
        assert!(result.is_err());
    }

    #[test]
    fn image_format_storage_layout() {
        assert_eq!(ImageFormat::Rgba8.bytes_per_block(), 4);
        assert_eq!(ImageFormat::Bc7.bytes_per_block(), 16);
        assert_eq!(ImageFormat::Astc4x4.block_dimensions(), (4, 4));
        assert_eq!(ImageFormat::Etc2.data_len_for_extent(5, 5), 64);
    }

    #[test]
    fn image_pixel_count() {
        let img = Image {
            width: 10,
            height: 20,
            format: ImageFormat::Rgba8,
            data: vec![0; 800],
            mips: Vec::new(),
        };
        assert_eq!(img.pixel_count(), 200);
        assert_eq!(img.expected_data_len(), 800);
        assert!(img.is_data_complete());
    }

    #[test]
    fn image_loader_registers_baked_and_authored_image_extensions() {
        let loader = ImageLoader;
        assert_eq!(
            loader.extensions(),
            &["acaciadata", "png", "jpg", "jpeg", "bmp", "tga", "gif"]
        );
    }

    #[test]
    fn image_loader_requires_a_registered_extension() {
        let mut ctx = LoadContext::new(AssetId::new());
        // Not ATEX: nothing in the bytes can stand in for the missing name.
        let error = ImageLoader
            .load(b"\x89PNG\r\n\x1a\n", &mut ctx)
            .expect_err("missing extension must be rejected");
        assert!(error.to_string().contains("no registered extension"));
    }

    #[test]
    fn image_loader_rejects_source_bytes_for_native_texture_extension() {
        let mut ctx = load_context("acaciadata");
        let error = ImageLoader
            .load(b"\x89PNG\r\n\x1a\n", &mut ctx)
            .expect_err("baked textures must only decode ATEX");
        assert!(error.to_string().contains("ATEX"));
    }

    #[cfg(feature = "codecs")]
    #[test]
    fn image_loader_rejects_payload_for_a_different_source_extension() {
        let png_bytes = minimal_2x2_png();
        let mut ctx = load_context("jpg");
        assert!(ImageLoader.load(&png_bytes, &mut ctx).is_err());
    }

    #[test]
    fn image_loader_decodes_atex_rgba_mips() {
        let bytes = atex_rgba8_2x2_mips();

        let loader = ImageLoader;
        let mut ctx = load_context("acaciadata");
        let img = loader.load(&bytes, &mut ctx).expect("should decode ATEX");
        assert_eq!(img.width, 2);
        assert_eq!(img.height, 2);
        assert_eq!(img.format, ImageFormat::Rgba8);
        assert_eq!(img.mip_count(), 2);
        assert_eq!(img.mip_level(1).unwrap().width, 1);
        assert!(img.is_data_complete());
    }

    #[test]
    fn image_loader_decodes_atex_compressed_format() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"ATEX");
        bytes.extend_from_slice(&ATEX_V1.to_le_bytes());
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(&ImageFormat::Bc7.stable_id().to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&[0u8; 16]);

        let loader = ImageLoader;
        let mut ctx = load_context("acaciadata");
        let img = loader.load(&bytes, &mut ctx).expect("should decode ATEX");
        assert_eq!(img.format, ImageFormat::Bc7);
        assert_eq!(img.expected_data_len(), 16);
        assert!(img.is_data_complete());
    }

    #[test]
    fn image_loader_rejects_bad_atex_length() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"ATEX");
        bytes.extend_from_slice(&ATEX_V1.to_le_bytes());
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(&ImageFormat::Bc7.stable_id().to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&15u32.to_le_bytes());
        bytes.extend_from_slice(&[0u8; 15]);

        let loader = ImageLoader;
        let mut ctx = load_context("acaciadata");
        let result = loader.load(&bytes, &mut ctx);
        assert!(result.is_err());
    }

    #[test]
    fn image_loader_rejects_unsupported_atex_version() {
        const UNSUPPORTED_VERSION: u32 = u32::MAX;
        let mut bytes = vec![0; ATEX_HEADER_LEN];
        bytes[..4].copy_from_slice(ATEX_MAGIC);
        bytes[4..8].copy_from_slice(&UNSUPPORTED_VERSION.to_le_bytes());

        let mut ctx = load_context("acaciadata");
        let err = ImageLoader
            .load(&bytes, &mut ctx)
            .expect_err("unsupported ATEX versions must be rejected");
        assert!(err
            .to_string()
            .contains(&format!("unsupported ATEX version {UNSUPPORTED_VERSION}")));
    }

    /// A packed catalog keys an importer's primary output by the *source* file
    /// it consumed, so the loader extension is `png` for an imported texture
    /// and `spriteatlas` for an atlas page while the bytes are the ATEX the
    /// import pipeline transcoded. Both must decode to exactly what the
    /// `acaciadata` path yields. The `png` case holds with or without the
    /// `codecs` feature: a packed build ships no loose-image decoder at all.
    #[test]
    fn image_loader_decodes_atex_under_source_file_extensions() {
        let bytes = atex_rgba8_2x2_mips();
        let baked = ImageLoader
            .load(&bytes, &mut load_context("acaciadata"))
            .expect("the baked extension must decode ATEX");

        for extension in ["spriteatlas", "png"] {
            let decoded = ImageLoader
                .load(&bytes, &mut load_context(extension))
                .unwrap_or_else(|error| panic!("ATEX keyed '.{extension}' must decode: {error}"));

            assert_eq!(decoded.width, baked.width, "{extension}");
            assert_eq!(decoded.height, baked.height, "{extension}");
            assert_eq!(decoded.format, baked.format, "{extension}");
            assert_eq!(decoded.data, baked.data, "{extension}");
            assert_eq!(decoded.mips, baked.mips, "{extension}");
            assert!(decoded.is_data_complete(), "{extension}");
        }
    }

    #[cfg(feature = "codecs")]
    #[test]
    fn integration_load_through_server() {
        let mut server = AssetServer::new();
        server.register_loader(ImageLoader);

        let png_bytes = minimal_2x2_png();
        let id = AssetId::new();
        let mut catalog = acacia_loader::DevelopmentCatalog::new();
        catalog.register(id, "Texture", "test.png", Some("project://assets/test.png"));
        server.add_catalog(catalog);
        let handle = server.load_from_bytes::<Image>(id, &png_bytes);

        assert_eq!(handle.state(), acacia_loader::HandleState::Loaded);
        let img = handle.get().unwrap();
        assert_eq!(img.width, 2);
        assert_eq!(img.height, 2);
    }
}

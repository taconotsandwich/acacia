//! Shared thumbnail decoding and preview wire encoding for assets.
//!
//! Image assets and assets claimed by a linked [`ThumbnailDecoder`] decode
//! from their source file to sRGB straight-alpha RGBA8 pixels (rows from top
//! to bottom, no row padding) and fit within [`THUMBNAIL_MAX_EDGE`].

use std::path::{Path, PathBuf};

use acacia_editor_protocol::EditorHostValue;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use image::{DynamicImage, GenericImageView as _, RgbaImage};

use crate::authoring_source::is_image_path;
use crate::package::{ThumbnailDecoder, thumbnail_decoder};
use crate::state::AssetEntry;

/// Edge length that decoded asset thumbnails fit within.
pub const THUMBNAIL_MAX_EDGE: u32 = 64;

/// Decoded asset thumbnail paired with the asset's own pixel size.
pub struct DecodedThumbnail<I = RgbaImage> {
    pub source_size: (u32, u32),
    pub image: I,
}

/// Resolve an asset's source file under `{project_path}/assets/...`.
pub fn project_asset_source_path(project_path: &str, asset_path: &str) -> PathBuf {
    let source = asset_path.split('#').next().unwrap_or(asset_path);
    let source = source.strip_prefix("assets/").unwrap_or(source);
    Path::new(project_path).join("assets").join(source)
}

/// Aspect-preserving fit of `decoded` within [`THUMBNAIL_MAX_EDGE`] as tightly
/// packed top-down sRGB straight-alpha RGBA8 pixels. Images already within the
/// thumbnail box keep their original pixels without upscaling.
pub fn fit_thumbnail(decoded: DynamicImage) -> Option<RgbaImage> {
    let (width, height) = decoded.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let thumb = if width > THUMBNAIL_MAX_EDGE || height > THUMBNAIL_MAX_EDGE {
        decoded.thumbnail(THUMBNAIL_MAX_EDGE, THUMBNAIL_MAX_EDGE).to_rgba8()
    } else {
        decoded.to_rgba8()
    };
    if thumb.width() == 0 || thumb.height() == 0 {
        return None;
    }
    Some(thumb)
}

/// Decode an image asset's source pixel size and fitted thumbnail.
pub fn decode_image_thumbnail(project_path: &str, asset_path: &str) -> Result<DecodedThumbnail, String> {
    let full = project_asset_source_path(project_path, asset_path);
    let decoded = image::open(&full).map_err(|err| {
        format!(
            "Preview image '{asset_path}' could not be read at '{}': {err}",
            full.display()
        )
    })?;
    let source_size = decoded.dimensions();
    let image = fit_thumbnail(decoded).ok_or_else(|| {
        format!(
            "Preview image '{asset_path}' at '{}' has zero dimensions",
            full.display()
        )
    })?;
    Ok(DecodedThumbnail { source_size, image })
}

/// Decode a package-owned asset's full-size frame dimensions and fitted
/// thumbnail through `decoder`.
pub fn decode_package_thumbnail(
    decoder: &ThumbnailDecoder,
    project_path: &str,
    asset_path: &str,
) -> Option<DecodedThumbnail> {
    let full = project_asset_source_path(project_path, asset_path);
    let decoded = (decoder.decode)(&full)?;
    let source_size = (decoded.width(), decoded.height());
    let image = fit_thumbnail(DynamicImage::ImageRgba8(decoded))?;
    Some(DecodedThumbnail { source_size, image })
}

/// Decode an asset's source pixel dimensions and thumbnail when it is an image
/// or claimed by a linked [`ThumbnailDecoder`]. Returns `Ok(None)` when the
/// asset has no decoded thumbnail.
pub fn decode_asset_preview(project_path: &str, asset: &AssetEntry) -> Result<Option<DecodedThumbnail>, String> {
    if is_image_path(&asset.path) {
        return decode_image_thumbnail(project_path, &asset.path).map(Some);
    }
    if let Some(decoder) = thumbnail_decoder(&asset.kind, &asset.path) {
        return Ok(decode_package_thumbnail(decoder, project_path, &asset.path));
    }
    Ok(None)
}

/// Wire value for the asset preview query (`Assets.GetPreview`).
///
/// `width` and `height` carry the asset's own pixel size (`0` and `0` for
/// assets without pixels such as 3D models); `image` carries the thumbnail's
/// own dimensions and tightly packed RGBA8 sRGB straight-alpha bytes as base64.
pub fn asset_preview_value(asset_id: &str, width: u32, height: u32, image: Option<&RgbaImage>) -> EditorHostValue {
    let encoded_image = match image {
        Some(rgba) => EditorHostValue::Object(
            [
                ("width".to_string(), u64::from(rgba.width()).into()),
                ("height".to_string(), u64::from(rgba.height()).into()),
                ("pixelsBase64".to_string(), BASE64.encode(rgba.as_raw()).into()),
            ]
            .into_iter()
            .collect(),
        ),
        None => EditorHostValue::Null,
    };
    EditorHostValue::Object(
        [
            ("asset".to_string(), asset_id.to_string().into()),
            ("width".to_string(), u64::from(width).into()),
            ("height".to_string(), u64::from(height).into()),
            ("image".to_string(), encoded_image),
        ]
        .into_iter()
        .collect(),
    )
}

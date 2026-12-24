//! AngelCode BMFont (`.fnt`) source importer.
//!
//! Reads a Text, XML, or Binary v3 `.fnt` descriptor and its sibling page
//! images confined inside the canonical asset root via
//! `acacia_import_core::canonical_source_input`, streams one bounded page
//! image at a time to compile 1-bit pixel masks, metrics, full-Unicode
//! codepoint map, and kerning pairs into a TrueType SFNT font binary,
//! validates the compiled bytes with `acacia_text::engine::font_from_bytes`,
//! and emits an `acacia.text.font` asset.

use std::fs;
use std::io::Cursor;
use std::path::{Component, Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult, ImportStage,
    Importer, ImporterMetadata, ImporterSettingField, ImporterSettings, ImporterSettingsSchema,
};
use acacia_core::Asset;
use acacia_import_core::canonical_source_input;
use image::{ImageReader, Limits, RgbaImage};

use crate::bmfont::sfnt::compile_bmfont_sfnt;
use crate::bmfont::{MAX_BMFONT_FILE_BYTES, parse_bmfont};

pub const BMFONT_IMPORTER_ALGORITHM: &str = "bmfont-pixel-sfnt-acaciadata";

const MAX_BMFONT_PAGE_FILE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_BMFONT_PAGE_DIMENSION: u32 = 8_192;
const MAX_BMFONT_TOTAL_PAGE_RGBA_BYTES: usize = 64 * 1024 * 1024;

pub(crate) fn bmfont_import_settings_schema() -> ImporterSettingsSchema {
    ImporterSettingsSchema::new([(
        "alpha_threshold",
        ImporterSettingField::optional(
            ImporterSettingField::integer(128, Some(1), Some(255)).expect("valid bmfont alpha_threshold setting"),
        ),
    )])
    .expect("bmfont importer settings schema must be valid")
}

pub(crate) fn decode_alpha_threshold(settings: &ImporterSettings) -> Result<u8, AssetRegistryError> {
    let materialized = bmfont_import_settings_schema()
        .materialize_optional_defaults(settings)
        .map_err(|err| AssetRegistryError::Import(format!("invalid bmfont importer settings: {err}")))?;
    let raw = materialized
        .values()
        .get("alpha_threshold")
        .and_then(|v| v.as_integer())
        .and_then(|v| u8::try_from(v).ok())
        .filter(|&v| v >= 1)
        .ok_or_else(|| AssetRegistryError::Import("invalid bmfont importer settings: $.alpha_threshold".to_string()))?;
    Ok(raw)
}

pub struct BmfontImporter;

impl Importer for BmfontImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "bmfont",
            BMFONT_IMPORTER_ALGORITHM,
            "acacia-rendering",
            ["fnt"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> ImporterSettingsSchema {
        bmfont_import_settings_schema()
    }

    fn analyze(&self, request: &ImportAnalyzeRequest) -> Result<ImportAnalysis, AssetRegistryError> {
        let _ = decode_alpha_threshold(request.settings())?;
        let asset_root = Path::new(request.asset_root());
        let source = canonical_source_input(
            Path::new(request.source_path()),
            asset_root,
            "BMFont asset root",
            "BMFont source",
        )?;
        let bytes = read_bounded_file(&source, MAX_BMFONT_FILE_BYTES, "BMFont file")?;
        let parsed = parse_bmfont(&bytes).map_err(|err| {
            AssetRegistryError::Import(format!("failed to parse BMFont '{}': {err}", source.display()))
        })?;
        let mut page_inputs = Vec::with_capacity(parsed.pages.len());
        for file in parsed.pages.values() {
            page_inputs.push(resolve_page_path(&source, asset_root, file)?);
        }
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?.with_source_inputs(page_inputs)?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let alpha_threshold = decode_alpha_threshold(ctx.settings())?;
        let asset_root = Path::new(ctx.asset_root());
        let source = canonical_source_input(
            Path::new(ctx.source_path()),
            asset_root,
            "BMFont asset root",
            "BMFont source",
        )?;
        let bytes = read_bounded_file(&source, MAX_BMFONT_FILE_BYTES, "BMFont file")?;
        let parsed = parse_bmfont(&bytes).map_err(|err| {
            AssetRegistryError::Import(format!("failed to parse BMFont '{}': {err}", source.display()))
        })?;

        let mut remaining_rgba_bytes = MAX_BMFONT_TOTAL_PAGE_RGBA_BYTES;

        let sfnt_bytes = compile_bmfont_sfnt(&parsed, alpha_threshold, |page_id| {
            let file = parsed
                .pages
                .get(&page_id)
                .ok_or_else(|| format!("undeclared BMFont page {page_id}"))?;
            let page_path = resolve_page_path(&source, asset_root, file).map_err(|err| err.to_string())?;
            decode_bounded_page_rgba(&page_path, MAX_BMFONT_PAGE_DIMENSION, &mut remaining_rgba_bytes)
        })
        .map_err(|err| AssetRegistryError::Import(format!("failed to compile BMFont '{}': {err}", source.display())))?;

        acacia_text::engine::font_from_bytes(&sfnt_bytes).map_err(|err| {
            AssetRegistryError::Import(format!(
                "compiled BMFont '{}' failed OpenType validation: {err}",
                source.display()
            ))
        })?;

        acacia_import_core::typed::write_payload(ctx, acacia_text::Font::TYPE_NAME.to_string(), &sfnt_bytes)
    }
}

fn read_bounded_file(path: &Path, max_bytes: u64, label: &str) -> Result<Vec<u8>, AssetRegistryError> {
    let meta = fs::metadata(path)
        .map_err(|err| AssetRegistryError::Import(format!("failed to inspect {label} '{}': {err}", path.display())))?;
    if meta.len() > max_bytes {
        return Err(AssetRegistryError::Import(format!(
            "{label} '{}' size {} exceeds maximum {max_bytes} bytes",
            path.display(),
            meta.len()
        )));
    }
    fs::read(path)
        .map_err(|err| AssetRegistryError::Import(format!("failed to read {label} '{}': {err}", path.display())))
}

fn decode_bounded_page_rgba(
    page_path: &Path,
    max_dim: u32,
    remaining_rgba_bytes: &mut usize,
) -> Result<RgbaImage, String> {
    let img_bytes =
        read_bounded_file(page_path, MAX_BMFONT_PAGE_FILE_BYTES, "BMFont page").map_err(|err| err.to_string())?;

    let header_reader = ImageReader::new(Cursor::new(&img_bytes))
        .with_guessed_format()
        .map_err(|err| format!("failed to probe BMFont page '{}': {err}", page_path.display()))?;
    let (width, height) = header_reader.into_dimensions().map_err(|err| {
        format!(
            "failed to read dimensions of BMFont page '{}': {err}",
            page_path.display()
        )
    })?;
    if width == 0 || height == 0 || width > max_dim || height > max_dim {
        return Err(format!(
            "BMFont page '{}' dimensions {width}x{height} must be within 1..={max_dim}",
            page_path.display()
        ));
    }

    let rgba_bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| format!("BMFont page '{}' RGBA byte size overflows", page_path.display()))?;
    if rgba_bytes > *remaining_rgba_bytes {
        return Err(format!(
            "BMFont page '{}' decoded RGBA size {rgba_bytes} exceeds remaining page budget {} \
             (max {MAX_BMFONT_TOTAL_PAGE_RGBA_BYTES})",
            page_path.display(),
            *remaining_rgba_bytes
        ));
    }
    *remaining_rgba_bytes -= rgba_bytes;

    let mut limits = Limits::default();
    limits.max_image_width = Some(max_dim);
    limits.max_image_height = Some(max_dim);
    limits.max_alloc = Some(rgba_bytes as u64);

    let mut decode_reader = ImageReader::new(Cursor::new(&img_bytes))
        .with_guessed_format()
        .map_err(|err| format!("failed to open BMFont page '{}': {err}", page_path.display()))?;
    decode_reader.limits(limits);
    let dynamic = decode_reader
        .decode()
        .map_err(|err| format!("failed to decode BMFont page '{}': {err}", page_path.display()))?;
    Ok(dynamic.to_rgba8())
}

pub(crate) fn resolve_page_path(
    source_fnt: &Path,
    asset_root: &Path,
    page_file: &str,
) -> Result<PathBuf, AssetRegistryError> {
    if page_file.trim().is_empty() || page_file.contains('\\') {
        return Err(AssetRegistryError::Import(format!(
            "BMFont page path '{page_file}' must be a normalized forward-slash relative path"
        )));
    }
    let rel = Path::new(page_file);
    if rel.is_absolute()
        || rel.components().any(|component| {
            matches!(
                component,
                Component::Prefix(_) | Component::RootDir | Component::CurDir | Component::ParentDir
            )
        })
    {
        return Err(AssetRegistryError::Import(format!(
            "BMFont page path '{page_file}' must not contain '..', '.', or root prefixes"
        )));
    }
    let parent = source_fnt.parent().ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "BMFont path '{}' has no parent directory",
            source_fnt.display()
        ))
    })?;
    let candidate = parent.join(rel);
    let kind = format!("BMFont page '{page_file}'");
    canonical_source_input(&candidate, asset_root, "BMFont asset root", &kind)
}

#[cfg(test)]
#[path = "tests/bmfont_importer/mod.rs"]
mod tests;

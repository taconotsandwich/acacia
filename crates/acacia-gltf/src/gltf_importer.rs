//! The glTF [`Importer`]: a thin frontend over the shared model IR.
//!
//! `import` reads the `.gltfimport` sidecar (a [`ModelImportSettings`]), resolves
//! it against the project, parses the source with the `gltf` crate while keeping
//! raw-encoded image bytes intact, translates the document into a
//! [`ModelDocument`](acacia_model_import::ModelDocument) via [`crate::frontend`],
//! and hands it to the shared [`emit_model`] emitter. All asset-shaping logic
//! lives in the shared crate; all glTF-specific decisions live in
//! [`crate::frontend`]. The same emitter backs the FBX importer, so both formats
//! produce identical asset structures.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterMetadata,
};
use acacia_model_import::{emit_model, ModelImportSettings, PassthroughEncoder, TextureEncoder};
use base64::Engine;

use crate::frontend::{self, ResolvedImage};
use crate::settings::{gltf_import_settings_path, normalize_texture_reference, ResolvedSettings};

/// V1 importer fingerprints distinguish the asset shape emitted with animation.
pub const GLTF_IMPORTER_STATIC_V1: &str = "v1-static";
pub const GLTF_IMPORTER_ANIMATED_V1: &str = "v1-animation";

/// Imports `.gltf` and `.glb` models (glTF 2.0, text and binary) into the
/// Acacia asset set.
pub struct GltfImporter;

impl GltfImporter {
    /// Import the glTF/GLB at `ctx.source_path()`, encoding embedded textures
    /// through `texture_encoder`. The [`Importer`] impl defaults to
    /// [`PassthroughEncoder`] (embedded bytes written verbatim); the asset
    /// pipeline injects an ATEX encoder so embedded textures are compressed
    /// like standalone image files.
    pub fn import_with_encoder(
        &self,
        ctx: &ImportExecuteRequest,
        texture_encoder: &dyn TextureEncoder,
    ) -> Result<ImportResult, AssetRegistryError> {
        self.import_with_encoder_and_animation(ctx, texture_encoder, cfg!(feature = "animation"))
    }

    pub fn import_with_encoder_and_animation(
        &self,
        ctx: &ImportExecuteRequest,
        texture_encoder: &dyn TextureEncoder,
        animation_enabled: bool,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source = PathBuf::from(ctx.source_path());
        let mut raw = load_sidecar(&source)?;
        if !animation_enabled || !cfg!(feature = "animation") {
            raw.import_animations = false;
            raw.import_skinning = false;
            raw.import_morphs = false;
        }
        let resolved = ResolvedSettings::resolve(&raw, ctx)?;

        let bytes = fs::read(&source)?;
        let gltf = gltf::Gltf::from_slice(&bytes)
            .map_err(|err| AssetRegistryError::Import(format!("glTF parse error: {err}")))?;
        let blob = gltf.blob.clone();
        let document = gltf.document;
        let base = source.parent();

        // `import_buffers` resolves external `.bin` files and the `.glb` blob
        // without touching image data, so encoded image bytes stay intact.
        let buffers = gltf::import_buffers(&document, base, blob)
            .map_err(|err| AssetRegistryError::Import(format!("glTF buffer load error: {err}")))?;

        let images = resolve_images(&document, &buffers, base);

        let doc = frontend::build_document(&document, &buffers, &images, &resolved);

        // A hard error is reserved for the case where the only geometry is
        // behind a mesh-compression extension the pipeline requires but cannot
        // decode -- otherwise unsupported primitives are diagnosed and skipped.
        if doc.meshes.is_empty()
            && document.meshes().count() > 0
            && requires_unsupported_compression(&document)
        {
            return Err(AssetRegistryError::Import(
                "glTF requires a mesh-compression extension (Draco or meshopt) that Acacia \
                 cannot decode, and no uncompressed geometry is available"
                    .to_string(),
            ));
        }

        emit_model(ctx, &doc, &raw, texture_encoder)
    }
}

impl Importer for GltfImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "gltf",
            if cfg!(feature = "animation") {
                GLTF_IMPORTER_ANIMATED_V1
            } else {
                GLTF_IMPORTER_STATIC_V1
            },
            "acacia-import-gltf",
            ["gltf", "glb"],
            ImportStage::Aggregate,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_model_import::model_import_settings_schema()
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        self.import_with_encoder(ctx, &PassthroughEncoder)
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        let source = Path::new(request.source_path());
        let sidecar = gltf_import_settings_path(source);
        let settings = load_sidecar(source)?;
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?
            .with_fingerprint_inputs(model_input_files(source))?
            .with_claimed_sources(vec![sidecar])?
            .with_resolved_asset_references(request, settings.asset_references())?)
    }
}

/// Every external file a glTF import depends on, resolved to filesystem paths:
/// the `.gltfimport` sidecar (when present), each external buffer URI, and each
/// external image URI. Data URIs and remote (`http(s)://`) URIs name no local
/// file and are excluded, matching what `import` reads. Shared by
/// [`GltfImporter::import_with_encoder`] and [`GltfImporter::analyze`]
/// so the registered input set never drifts from what the import reads.
///
/// This parses only the glTF JSON header (`Gltf::from_slice` does not import
/// external buffers), so it is cheap to run on every discovery/stale pass.
/// Missing-but-named files are still listed so their later creation triggers a
/// reimport.
pub fn model_input_files(source: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let sidecar = gltf_import_settings_path(source);
    files.push(sidecar);
    if let Ok(bytes) = fs::read(source) {
        if let Ok(gltf) = gltf::Gltf::from_slice(&bytes) {
            let base = source.parent();
            for buffer in gltf.document.buffers() {
                if let gltf::buffer::Source::Uri(uri) = buffer.source() {
                    if let Some(path) = uri_to_path(base, uri) {
                        files.push(path);
                    }
                }
            }
            for image in gltf.document.images() {
                if let gltf::image::Source::Uri { uri, .. } = image.source() {
                    if let Some(path) = uri_to_path(base, uri) {
                        files.push(path);
                    }
                }
            }
        }
    }
    files.sort();
    files.dedup();
    files
}

fn load_sidecar(source: &Path) -> Result<ModelImportSettings, AssetRegistryError> {
    let path = gltf_import_settings_path(source);
    if !path.exists() {
        return Ok(ModelImportSettings::default());
    }
    let text = fs::read_to_string(&path)?;
    toml::from_str::<ModelImportSettings>(&text).map_err(|err| {
        AssetRegistryError::Import(format!(
            "invalid glTF import settings {}: {err}",
            path.display()
        ))
    })
}

fn requires_unsupported_compression(document: &gltf::Document) -> bool {
    document
        .extensions_required()
        .any(|ext| ext == "KHR_draco_mesh_compression" || ext == "EXT_meshopt_compression")
}

/// Resolve every glTF image to raw encoded bytes. Buffer-view and data-URI
/// images are embedded; external-URI images are read from disk. The bytes are
/// never decoded, so the emitter's texture encoder transcodes from the original
/// source. Input-file registration is handled up front via [`model_input_files`],
/// so this no longer touches the context.
fn resolve_images(
    document: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    base: Option<&Path>,
) -> Vec<ResolvedImage> {
    let mut images = Vec::new();
    for image in document.images() {
        images.push(resolve_image(&image, buffers, base));
    }
    images
}

fn resolve_image(
    image: &gltf::Image,
    buffers: &[gltf::buffer::Data],
    base: Option<&Path>,
) -> ResolvedImage {
    match image.source() {
        gltf::image::Source::View { view, .. } => {
            let buffer = &buffers[view.buffer().index()];
            let start = view.offset();
            let end = start + view.length();
            let bytes = buffer
                .0
                .get(start..end)
                .map(<[u8]>::to_vec)
                .unwrap_or_default();
            let resolved = !bytes.is_empty();
            ResolvedImage {
                reference: String::new(),
                bytes,
                suggested_name: None,
                resolved,
            }
        }
        gltf::image::Source::Uri { uri, .. } => {
            if let Some(bytes) = decode_data_uri(uri) {
                return ResolvedImage {
                    reference: String::new(),
                    bytes,
                    suggested_name: None,
                    resolved: true,
                };
            }
            let reference = normalize_texture_reference(uri);
            match uri_to_path(base, uri).and_then(|path| fs::read(&path).ok().map(|b| (path, b))) {
                Some((path, bytes)) => {
                    let suggested_name = path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .map(str::to_string);
                    ResolvedImage {
                        reference,
                        bytes,
                        suggested_name,
                        resolved: true,
                    }
                }
                None => ResolvedImage {
                    reference,
                    bytes: Vec::new(),
                    suggested_name: file_name_of(uri),
                    resolved: false,
                },
            }
        }
    }
}

fn decode_data_uri(uri: &str) -> Option<Vec<u8>> {
    let rest = uri.strip_prefix("data:")?;
    let encoded = rest.split(";base64,").nth(1)?;
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()
}

/// Resolve a glTF buffer/image URI to a local filesystem path, or `None` for
/// data URIs and non-file remote schemes.
fn uri_to_path(base: Option<&Path>, uri: &str) -> Option<PathBuf> {
    if uri.starts_with("data:") || uri.starts_with("http://") || uri.starts_with("https://") {
        return None;
    }
    let base = base?;
    let relative = uri
        .strip_prefix("file://")
        .or_else(|| uri.strip_prefix("file:"))
        .unwrap_or(uri);
    let decoded = percent_decode(relative);
    let path = Path::new(&decoded);
    if path.is_absolute() {
        Some(path.to_path_buf())
    } else {
        Some(base.join(path))
    }
}

fn file_name_of(uri: &str) -> Option<String> {
    let decoded = percent_decode(uri);
    Path::new(&decoded)
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex_value(bytes[i + 1]), hex_value(bytes[i + 2])) {
                out.push(high * 16 + low);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn analyze_request(source: &Path, asset_root: &Path) -> ImportAnalyzeRequest {
        let asset_id = acacia_core::AssetId::new();
        let source_key = acacia_asset::AssetKey::project("assets/test.gltf").unwrap();
        ImportAnalyzeRequest::new(
            asset_id,
            source_key.clone(),
            source.to_string_lossy(),
            asset_root.to_string_lossy(),
            acacia_asset::ImporterSettings::empty(),
            acacia_asset::ImportTarget::default(),
            [(source_key, asset_id)].into_iter().collect(),
        )
        .unwrap()
    }

    #[test]
    fn extensions_are_ordered_gltf_then_glb() {
        assert_eq!(GltfImporter.metadata().extensions, &["gltf", "glb"]);
    }

    #[test]
    fn decodes_base64_data_uri() {
        // "data:application/octet-stream;base64,AQID" -> [1, 2, 3]
        let bytes = decode_data_uri("data:application/octet-stream;base64,AQID").unwrap();
        assert_eq!(bytes, vec![1, 2, 3]);
        assert!(decode_data_uri("textures/color.png").is_none());
    }

    #[test]
    fn percent_decodes_uri_paths() {
        assert_eq!(percent_decode("a%20b.png"), "a b.png");
        assert_eq!(percent_decode("plain.png"), "plain.png");
        assert_eq!(percent_decode("%41%42"), "AB");
    }

    #[test]
    fn uri_to_path_joins_relative_against_base() {
        let base = Path::new("/models");
        assert_eq!(
            uri_to_path(Some(base), "textures/color.png"),
            Some(PathBuf::from("/models/textures/color.png"))
        );
        assert_eq!(
            uri_to_path(Some(base), "sub%20dir/color.png"),
            Some(PathBuf::from("/models/sub dir/color.png"))
        );
        assert!(uri_to_path(Some(base), "data:foo").is_none());
        assert!(uri_to_path(Some(base), "https://example.com/x.png").is_none());
    }

    /// A `.gltf` naming an external `.bin` buffer and an external image reports
    /// both as filesystem inputs, while a data-URI image contributes no external
    /// file (its bytes live in the source and are covered by the source hash).
    #[test]
    fn model_input_files_lists_external_buffer_and_image_not_data_uri() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gltf = dir.path().join("scene.gltf");
        // Minimal valid glTF: one external buffer, one external-URI image, one
        // data-URI image. `Gltf::from_slice` parses this header without importing
        // the buffer, so the (absent) `.bin`/`.png` need not exist on disk.
        let json = r#"{
            "asset": {"version": "2.0"},
            "buffers": [{"uri": "geometry.bin", "byteLength": 4}],
            "images": [
                {"uri": "textures/color.png"},
                {"uri": "data:image/png;base64,AQID"}
            ]
        }"#;
        fs::write(&gltf, json).expect("write gltf");

        let inputs = model_input_files(&gltf);
        assert!(
            inputs.contains(&dir.path().join("geometry.bin")),
            "external buffer must be listed: {inputs:?}"
        );
        assert!(
            inputs.contains(&dir.path().join("textures/color.png")),
            "external image must be listed: {inputs:?}"
        );
        assert!(
            !inputs.iter().any(|p| p.to_string_lossy().contains("data:")),
            "data-URI image must not be listed as a file: {inputs:?}"
        );
    }

    /// The sidecar and missing external references are always listed so their
    /// later creation triggers a reimport. Only the sidecar is claimed.
    #[test]
    fn analysis_claims_sidecar_but_not_external_inputs() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gltf = dir.path().join("scene.gltf");
        fs::write(
            &gltf,
            r#"{"asset": {"version": "2.0"}, "buffers": [{"uri": "missing.bin", "byteLength": 4}]}"#,
        )
        .expect("write gltf");

        let inputs = model_input_files(&gltf);
        let sidecar = gltf_import_settings_path(&gltf);
        assert!(
            inputs.contains(&sidecar),
            "absent sidecar must still be fingerprinted: {inputs:?}"
        );
        assert!(
            inputs.contains(&dir.path().join("missing.bin")),
            "missing buffer must still be listed: {inputs:?}"
        );

        let analysis = GltfImporter
            .analyze(&analyze_request(&gltf, dir.path()))
            .expect("analyze glTF");
        assert_eq!(analysis.claimed_sources(), vec![sidecar]);
        assert!(!analysis
            .claimed_sources()
            .contains(&dir.path().join("missing.bin")));
    }

    fn write_texture_sidecar(source: &Path, reference: &str) {
        fs::write(
            gltf_import_settings_path(source),
            format!("[textures]\n\"albedo.png\" = \"{reference}\"\n"),
        )
        .unwrap();
    }

    #[test]
    fn analysis_declares_model_sidecar_texture_references() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("model.gltf");
        let source_id = acacia_core::AssetId::new();
        let texture_id = acacia_core::AssetId::new();
        let source_key = acacia_asset::AssetKey::project("assets/model.gltf").unwrap();
        let texture_key = acacia_asset::AssetKey::project("assets/albedo.png").unwrap();
        let reference = texture_key.as_str().to_owned();
        write_texture_sidecar(&source, &reference);
        let request = ImportAnalyzeRequest::new(
            source_id,
            source_key.clone(),
            source.to_string_lossy(),
            dir.path().to_string_lossy(),
            acacia_asset::ImporterSettings::empty(),
            acacia_asset::ImportTarget::default(),
            [(source_key, source_id), (texture_key, texture_id)]
                .into_iter()
                .collect(),
        )
        .unwrap();

        let analysis = GltfImporter.analyze(&request).unwrap();
        analysis.validate_for(&request).unwrap();
        assert_eq!(
            analysis.resolved_asset_references().get(&reference),
            Some(&texture_id)
        );
        assert_eq!(analysis.external_asset_dependencies(), &[texture_id]);

        let execute =
            acacia_asset::ImportExecuteRequest::from_analysis(&request, &analysis, "/tmp").unwrap();
        assert_eq!(
            execute.resolve_asset_reference(&reference),
            Some(texture_id)
        );
        assert_eq!(
            execute.resolve_asset_reference("project://assets/undeclared.png"),
            None
        );
    }

    #[test]
    fn analysis_rejects_unknown_model_sidecar_texture_references() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("model.gltf");
        let source_id = acacia_core::AssetId::new();
        let source_key = acacia_asset::AssetKey::project("assets/model.gltf").unwrap();
        let reference = "project://assets/missing.png";
        write_texture_sidecar(&source, reference);
        let request = ImportAnalyzeRequest::new(
            source_id,
            source_key.clone(),
            source.to_string_lossy(),
            dir.path().to_string_lossy(),
            acacia_asset::ImporterSettings::empty(),
            acacia_asset::ImportTarget::default(),
            [(source_key, source_id)].into_iter().collect(),
        )
        .unwrap();

        let error = GltfImporter.analyze(&request).unwrap_err();
        assert!(error.to_string().contains(reference));
    }
}

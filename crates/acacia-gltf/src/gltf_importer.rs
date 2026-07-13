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

use acacia_asset::{AssetRegistryError, ImportContext, ImportResult, Importer};
use acacia_model_import::{emit_model, ModelImportSettings, PassthroughEncoder, TextureEncoder};
use base64::Engine;

use crate::frontend::{self, ResolvedImage};
use crate::settings::{gltf_import_settings_path, normalize_texture_reference, ResolvedSettings};

/// Importer logic version for glTF, participating in the input fingerprint.
/// Bumped `1` -> `2` at the full-import cutover (the earlier importer emitted a
/// first-primitive geometry stub), so caches fingerprinted under the stub
/// importer reimport instead of being served stale. Bumped `2` -> `3` for
/// strict-v1 generated-node dimensions, `3` -> `4` for root-owned animation
/// controllers and ordinary-node transform targets, and `4` -> `5` when
/// PBR-extension texture samplers began round-tripping per slot. Bumped to `6`
/// for value-aware shared UV transforms and explicit combined-specular loss.
pub const GLTF_IMPORTER_VERSION_STATIC: &str = "7-static";
pub const GLTF_IMPORTER_VERSION_ANIMATED: &str = "7-animation";

pub const fn gltf_importer_version(animation_enabled: bool) -> &'static str {
    if animation_enabled && cfg!(feature = "animation") {
        GLTF_IMPORTER_VERSION_ANIMATED
    } else {
        GLTF_IMPORTER_VERSION_STATIC
    }
}

/// Imports `.gltf` and `.glb` models (glTF 2.0, text and binary) into the
/// Acacia asset set.
pub struct GltfImporter;

impl GltfImporter {
    /// Import the glTF/GLB at `ctx.source_path`, encoding embedded textures
    /// through `texture_encoder`. The [`Importer`] impl defaults to
    /// [`PassthroughEncoder`] (embedded bytes written verbatim); the asset
    /// pipeline injects an ATEX encoder so embedded textures are compressed
    /// like standalone image files.
    pub fn import_with_encoder(
        &self,
        ctx: &mut ImportContext,
        texture_encoder: &dyn TextureEncoder,
    ) -> Result<ImportResult, AssetRegistryError> {
        self.import_with_encoder_and_animation(ctx, texture_encoder, cfg!(feature = "animation"))
    }

    pub fn import_with_encoder_and_animation(
        &self,
        ctx: &mut ImportContext,
        texture_encoder: &dyn TextureEncoder,
        animation_enabled: bool,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source = PathBuf::from(&ctx.source_path);
        let mut raw = load_sidecar(&source)?;
        if !animation_enabled || !cfg!(feature = "animation") {
            raw.import_animations = false;
            raw.import_skinning = false;
            raw.import_morphs = false;
        }
        let resolved = ResolvedSettings::resolve(&raw, ctx)?;

        // Register every file the import reads through the same discovery
        // `input_files_for` uses, so the pre-flight and post-import fingerprints
        // agree and editing the sidecar or any external buffer/image (or creating
        // a currently-missing one) triggers a reimport.
        for input in model_input_files(&source) {
            ctx.add_input_file(input);
        }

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
    fn extensions(&self) -> &[&str] {
        &["gltf", "glb"]
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        self.import_with_encoder(ctx, &PassthroughEncoder)
    }

    fn input_files_for(&self, source: &Path, _asset_dir: &Path) -> Vec<PathBuf> {
        model_input_files(source)
    }

    fn version(&self) -> &'static str {
        gltf_importer_version(cfg!(feature = "animation"))
    }
}

/// Every external file a glTF import depends on, resolved to filesystem paths:
/// the `.gltfimport` sidecar (when present), each external buffer URI, and each
/// external image URI. Data URIs and remote (`http(s)://`) URIs name no local
/// file and are excluded, matching what `import` reads. Shared by
/// [`GltfImporter::import_with_encoder`] and [`GltfImporter::input_files_for`]
/// so the registered input set never drifts from what the import reads.
///
/// This parses only the glTF JSON header (`Gltf::from_slice` does not import
/// external buffers), so it is cheap to run on every discovery/stale pass.
/// Missing-but-named files are still listed so their later creation triggers a
/// reimport.
pub fn model_input_files(source: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let sidecar = gltf_import_settings_path(source);
    if sidecar.exists() {
        files.push(sidecar);
    }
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

    #[test]
    fn extensions_are_ordered_gltf_then_glb() {
        assert_eq!(GltfImporter.extensions(), &["gltf", "glb"]);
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

    /// The sidecar is listed only when it exists, and a missing external
    /// reference is still listed so its later creation triggers a reimport.
    #[test]
    fn model_input_files_lists_sidecar_when_present() {
        let dir = tempfile::tempdir().expect("tempdir");
        let gltf = dir.path().join("scene.gltf");
        fs::write(
            &gltf,
            r#"{"asset": {"version": "2.0"}, "buffers": [{"uri": "missing.bin", "byteLength": 4}]}"#,
        )
        .expect("write gltf");

        let without_sidecar = model_input_files(&gltf);
        assert!(
            !without_sidecar.contains(&gltf_import_settings_path(&gltf)),
            "absent sidecar must not be listed: {without_sidecar:?}"
        );
        assert!(
            without_sidecar.contains(&dir.path().join("missing.bin")),
            "missing buffer must still be listed: {without_sidecar:?}"
        );

        fs::write(gltf_import_settings_path(&gltf), "scale = 1.0\n").expect("write sidecar");
        let with_sidecar = model_input_files(&gltf);
        assert!(
            with_sidecar.contains(&gltf_import_settings_path(&gltf)),
            "present sidecar must be listed: {with_sidecar:?}"
        );
    }
}

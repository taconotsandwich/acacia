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
        let source = PathBuf::from(&ctx.source_path);
        let raw = load_sidecar(&source)?;
        let resolved = ResolvedSettings::resolve(&raw, ctx)?;

        let sidecar = gltf_import_settings_path(&source);
        if sidecar.exists() {
            ctx.add_input_file(sidecar);
        }

        let bytes = fs::read(&source)?;
        let gltf = gltf::Gltf::from_slice(&bytes)
            .map_err(|err| AssetRegistryError::Import(format!("glTF parse error: {err}")))?;
        let blob = gltf.blob.clone();
        let document = gltf.document;
        let base = source.parent();

        // External buffer files feed the composite input fingerprint.
        for buffer in document.buffers() {
            if let gltf::buffer::Source::Uri(uri) = buffer.source() {
                if let Some(path) = uri_to_path(base, uri) {
                    if path.exists() {
                        ctx.add_input_file(path);
                    }
                }
            }
        }

        // `import_buffers` resolves external `.bin` files and the `.glb` blob
        // without touching image data, so encoded image bytes stay intact.
        let buffers = gltf::import_buffers(&document, base, blob)
            .map_err(|err| AssetRegistryError::Import(format!("glTF buffer load error: {err}")))?;

        let images = resolve_images(ctx, &document, &buffers, base);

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

/// Resolve every glTF image to raw encoded bytes, registering external image
/// files as import inputs. Buffer-view and data-URI images are embedded; the
/// bytes are never decoded, so the emitter's texture encoder transcodes from
/// the original source.
fn resolve_images(
    ctx: &mut ImportContext,
    document: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    base: Option<&Path>,
) -> Vec<ResolvedImage> {
    let mut images = Vec::new();
    for image in document.images() {
        images.push(resolve_image(ctx, &image, buffers, base));
    }
    images
}

fn resolve_image(
    ctx: &mut ImportContext,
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
            match uri_to_path(base, uri) {
                Some(path) => match fs::read(&path) {
                    Ok(bytes) => {
                        ctx.add_input_file(path.clone());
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
                    Err(_) => ResolvedImage {
                        reference,
                        bytes: Vec::new(),
                        suggested_name: file_name_of(uri),
                        resolved: false,
                    },
                },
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
}

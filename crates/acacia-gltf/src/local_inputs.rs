use std::fs;
use std::path::{Path, PathBuf};

use acacia_asset::AssetRegistryError;
use acacia_model_import::{canonical_model_texture_reference, ModelSourceDependency};
use base64::Engine;

use crate::frontend::ResolvedImage;

pub(crate) struct LoadedGltf {
    pub document: gltf::Document,
    pub buffers: Vec<gltf::buffer::Data>,
    pub images: Vec<ResolvedImage>,
    pub dependencies: Vec<ModelSourceDependency>,
}

pub(crate) fn load_gltf_inputs(source: &Path) -> Result<LoadedGltf, AssetRegistryError> {
    let source_bytes = fs::read(source)?;
    let parsed = gltf::Gltf::from_slice(&source_bytes)
        .map_err(|error| AssetRegistryError::Import(format!("glTF parse error: {error}")))?;
    let document = parsed.document;
    let (buffers, mut dependencies) = load_buffers(&document, source.parent(), parsed.blob)?;
    let (images, image_dependencies) = load_images(&document, &buffers, source.parent())?;
    dependencies.extend(image_dependencies);

    Ok(LoadedGltf {
        document,
        buffers,
        images,
        dependencies,
    })
}

fn load_buffers(
    document: &gltf::Document,
    base: Option<&Path>,
    blob: Option<Vec<u8>>,
) -> Result<(Vec<gltf::buffer::Data>, Vec<ModelSourceDependency>), AssetRegistryError> {
    let mut buffers = Vec::new();
    let mut dependencies = Vec::new();
    for buffer in document.buffers() {
        let bytes = match buffer.source() {
            gltf::buffer::Source::Bin => blob.clone().ok_or_else(|| {
                AssetRegistryError::Import(format!(
                    "glTF buffer {} requires a missing GLB binary chunk",
                    buffer.index()
                ))
            })?,
            gltf::buffer::Source::Uri(uri) => match load_uri(base, uri, "buffer")? {
                LoadedUri::Data(bytes) => bytes,
                LoadedUri::File { path, bytes } => {
                    dependencies.push(ModelSourceDependency::auxiliary(
                        canonical_model_texture_reference(uri),
                        path,
                    ));
                    bytes
                }
            },
        };
        if bytes.len() < buffer.length() {
            return Err(AssetRegistryError::Import(format!(
                "glTF buffer {} declares {} bytes but only {} were loaded",
                buffer.index(),
                buffer.length(),
                bytes.len()
            )));
        }
        buffers.push(gltf::buffer::Data(bytes));
    }
    Ok((buffers, dependencies))
}

fn load_images(
    document: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    base: Option<&Path>,
) -> Result<(Vec<ResolvedImage>, Vec<ModelSourceDependency>), AssetRegistryError> {
    let mut images = Vec::new();
    let mut dependencies = Vec::new();
    for image in document.images() {
        let resolved = match image.source() {
            gltf::image::Source::View { view, .. } => {
                let buffer = buffers.get(view.buffer().index()).ok_or_else(|| {
                    AssetRegistryError::Import(format!(
                        "glTF image {} references missing buffer {}",
                        image.index(),
                        view.buffer().index()
                    ))
                })?;
                let end = view.offset().checked_add(view.length()).ok_or_else(|| {
                    AssetRegistryError::Import(format!(
                        "glTF image {} buffer view overflows",
                        image.index()
                    ))
                })?;
                let bytes = buffer.0.get(view.offset()..end).ok_or_else(|| {
                    AssetRegistryError::Import(format!(
                        "glTF image {} buffer view is outside buffer {}",
                        image.index(),
                        view.buffer().index()
                    ))
                })?;
                if bytes.is_empty() {
                    return Err(AssetRegistryError::Import(format!(
                        "glTF image {} has no encoded bytes",
                        image.index()
                    )));
                }
                ResolvedImage {
                    reference: String::new(),
                    bytes: bytes.to_vec(),
                    suggested_name: None,
                }
            }
            gltf::image::Source::Uri { uri, .. } => match load_uri(base, uri, "image")? {
                LoadedUri::Data(bytes) => {
                    if bytes.is_empty() {
                        return Err(AssetRegistryError::Import(format!(
                            "glTF image {} has no encoded bytes",
                            image.index()
                        )));
                    }
                    ResolvedImage {
                        reference: String::new(),
                        bytes,
                        suggested_name: None,
                    }
                }
                LoadedUri::File { path, bytes } => {
                    if bytes.is_empty() {
                        return Err(AssetRegistryError::Import(format!(
                            "glTF image {} has no encoded bytes",
                            image.index()
                        )));
                    }
                    let suggested_name = path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .map(str::to_owned);
                    dependencies.push(ModelSourceDependency::texture(
                        canonical_model_texture_reference(uri),
                        path,
                    ));
                    ResolvedImage {
                        reference: canonical_model_texture_reference(uri),
                        bytes,
                        suggested_name,
                    }
                }
            },
        };
        images.push(resolved);
    }
    Ok((images, dependencies))
}

enum LoadedUri {
    Data(Vec<u8>),
    File { path: PathBuf, bytes: Vec<u8> },
}

fn load_uri(base: Option<&Path>, uri: &str, kind: &str) -> Result<LoadedUri, AssetRegistryError> {
    if uri.starts_with("data:") {
        return Ok(LoadedUri::Data(decode_data_uri(uri)?));
    }
    let relative = if let Some(value) = uri.strip_prefix("file://") {
        value
    } else if let Some(value) = uri.strip_prefix("file:") {
        value
    } else {
        if uri_scheme(uri).is_some() {
            return Err(AssetRegistryError::Import(format!(
                "unsupported glTF {kind} URI scheme: {uri}"
            )));
        }
        uri
    };
    let decoded = percent_decode_text(relative)?;
    let candidate = Path::new(&decoded);
    let candidate = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        base.ok_or_else(|| {
            AssetRegistryError::Import(format!("glTF {kind} URI has no source directory: {uri}"))
        })?
        .join(candidate)
    };
    let path = fs::canonicalize(&candidate).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to resolve glTF {kind} URI '{uri}' at '{}': {error}",
            candidate.display()
        ))
    })?;
    let bytes = fs::read(&path).map_err(|error| {
        AssetRegistryError::Import(format!(
            "failed to read glTF {kind} URI '{uri}' at '{}': {error}",
            path.display()
        ))
    })?;
    Ok(LoadedUri::File { path, bytes })
}

fn uri_scheme(uri: &str) -> Option<&str> {
    let colon = uri.find(':')?;
    let separator = uri.find(['/', '\\']).unwrap_or(usize::MAX);
    (colon < separator).then(|| &uri[..colon])
}

fn decode_data_uri(uri: &str) -> Result<Vec<u8>, AssetRegistryError> {
    let payload = uri
        .strip_prefix("data:")
        .ok_or_else(|| AssetRegistryError::Import(format!("invalid glTF data URI: {uri}")))?;
    let (metadata, encoded) = payload.split_once(',').ok_or_else(|| {
        AssetRegistryError::Import("glTF data URI is missing its payload separator".to_string())
    })?;
    if metadata.ends_with(";base64") {
        return base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|error| {
                AssetRegistryError::Import(format!("invalid base64 glTF data URI: {error}"))
            });
    }
    percent_decode_bytes(encoded)
}

fn percent_decode_text(input: &str) -> Result<String, AssetRegistryError> {
    String::from_utf8(percent_decode_bytes(input)?).map_err(|error| {
        AssetRegistryError::Import(format!("glTF URI is not valid UTF-8: {error}"))
    })
}

fn percent_decode_bytes(input: &str) -> Result<Vec<u8>, AssetRegistryError> {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'%' {
            decoded.push(bytes[index]);
            index += 1;
            continue;
        }
        if index + 2 >= bytes.len() {
            return Err(AssetRegistryError::Import(format!(
                "truncated percent escape in glTF URI: {input}"
            )));
        }
        let high = hex_value(bytes[index + 1]).ok_or_else(|| {
            AssetRegistryError::Import(format!("invalid percent escape in glTF URI: {input}"))
        })?;
        let low = hex_value(bytes[index + 2]).ok_or_else(|| {
            AssetRegistryError::Import(format!("invalid percent escape in glTF URI: {input}"))
        })?;
        decoded.push(high * 16 + low);
        index += 3;
    }
    Ok(decoded)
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
    fn percent_decoding_is_strict() {
        assert_eq!(percent_decode_text("a%20b.png").unwrap(), "a b.png");
        assert!(percent_decode_text("a%2.png").is_err());
        assert!(percent_decode_text("a%XZ.png").is_err());
    }

    #[test]
    fn data_uri_supports_base64_and_percent_encoded_payloads() {
        assert_eq!(
            decode_data_uri("data:application/octet-stream;base64,AQID").unwrap(),
            vec![1, 2, 3]
        );
        assert_eq!(decode_data_uri("data:text/plain,a%20b").unwrap(), b"a b");
    }
}

use std::{
    fs,
    path::{Path, PathBuf},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};

const FIXTURE_ROOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/c9_import_workflows"
);

#[derive(Debug)]
pub(super) struct ReviewedModelSource {
    pub(super) gltf: PathBuf,
    pub(super) geometry: PathBuf,
    pub(super) texture: PathBuf,
}

pub(super) fn write_project_manifest(project: &Path, packages: &[&str]) -> Result<(), String> {
    let enabled = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    fs::write(
        project.join("acacia.toml"),
        format!(
            "[project]\nname = \"reviewed-import\"\nversion = \"0.1.0\"\n\n\
             [engine]\nversion = \"0.1.0\"\n\n\
             [engine.packages]\nenabled = [{enabled}]\n"
        ),
    )
    .map_err(|error| format!("write reviewed import project manifest: {error}"))?;
    fs::create_dir_all(project.join("assets"))
        .map_err(|error| format!("create reviewed import asset directory: {error}"))
}

pub(super) fn materialize_model_source(project: &Path) -> Result<ReviewedModelSource, String> {
    let root = project.join("reviewed-source");
    let texture_dir = root.join("textures");
    fs::create_dir_all(&texture_dir)
        .map_err(|error| format!("create reviewed model source directory: {error}"))?;
    let gltf = root.join("reviewed-textured.gltf");
    let geometry = root.join("reviewed-geometry.bin");
    let texture = texture_dir.join("reviewed-red.png");
    fs::write(&gltf, fixture_text("reviewed-textured.gltf")?)
        .map_err(|error| format!("write reviewed glTF source: {error}"))?;
    fs::write(
        &geometry,
        decode_hex(fixture_text("reviewed-geometry.hex")?)?,
    )
    .map_err(|error| format!("write reviewed geometry source: {error}"))?;
    fs::write(
        &texture,
        decode_base64(fixture_text("reviewed-red.png.b64")?)?,
    )
    .map_err(|error| format!("write reviewed texture source: {error}"))?;
    Ok(ReviewedModelSource {
        gltf,
        geometry,
        texture,
    })
}

pub(super) fn materialize_terrain(project: &Path) -> Result<PathBuf, String> {
    let destination = project.join("assets/reviewed-height.png");
    fs::write(
        &destination,
        decode_base64(fixture_text("terrain-height-5x5.png.b64")?)?,
    )
    .map_err(|error| {
        format!(
            "write reviewed terrain heightmap {}: {error}",
            destination.display()
        )
    })?;
    Ok(destination)
}

pub(super) fn materialize_rejected_source(
    project: &Path,
    file_name: &str,
) -> Result<PathBuf, String> {
    let source = project.join(file_name);
    if !source.is_file() {
        return Err(format!(
            "reviewed rejected-import source {} is absent",
            source.display()
        ));
    }
    let destination = project.join("assets").join(file_name);
    fs::copy(&source, &destination).map_err(|error| {
        format!(
            "copy reviewed rejected-import source {} to {}: {error}",
            source.display(),
            destination.display()
        )
    })?;
    Ok(destination)
}

pub(in crate::scenario) fn fixture_text(name: &str) -> Result<&'static str, String> {
    match name {
        "reviewed-textured.gltf" => Ok(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/c9_import_workflows/reviewed-textured.gltf"
        ))),
        "reviewed-geometry.hex" => Ok(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/c9_import_workflows/reviewed-geometry.hex"
        ))),
        "reviewed-red.png.b64" => Ok(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/c9_import_workflows/reviewed-red.png.b64"
        ))),
        "malformed.gltf" => Ok(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/c9_import_workflows/malformed.gltf"
        ))),
        "missing-dependency.gltf" => Ok(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/c9_import_workflows/missing-dependency.gltf"
        ))),
        "terrain-height-5x5.png.b64" => Ok(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/c9_import_workflows/terrain-height-5x5.png.b64"
        ))),
        other => Err(format!(
            "unknown reviewed import fixture `{other}` below {FIXTURE_ROOT}"
        )),
    }
}

pub(in crate::scenario) fn decode_base64(encoded: &str) -> Result<Vec<u8>, String> {
    STANDARD
        .decode(encoded.trim())
        .map_err(|error| format!("reviewed base64 fixture must decode: {error}"))
}

pub(in crate::scenario) fn decode_hex(encoded: &str) -> Result<Vec<u8>, String> {
    let encoded = encoded.trim().as_bytes();
    if !encoded.len().is_multiple_of(2) {
        return Err("reviewed hex fixture contains an incomplete byte".to_owned());
    }
    encoded
        .as_chunks::<2>()
        .0
        .iter()
        .enumerate()
        .map(|(index, pair)| {
            let high = hex_nibble(pair[0])
                .ok_or_else(|| format!("invalid reviewed hex at byte {}", index * 2))?;
            let low = hex_nibble(pair[1])
                .ok_or_else(|| format!("invalid reviewed hex at byte {}", index * 2 + 1))?;
            Ok((high << 4) | low)
        })
        .collect()
}

const fn hex_nibble(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

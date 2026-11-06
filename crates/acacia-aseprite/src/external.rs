use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::{
    AsepriteDocument, AsepriteError, ExternalFile, ExternalFileKind, PixelEncoding, PixelImage,
    Tileset, decode_document,
};

const MAX_EXTERNAL_DEPTH: usize = 32;
const MAX_EXTERNAL_INPUTS: usize = 4096;

pub(crate) fn collect_external_inputs(
    source: &Path,
    asset_dir: &Path,
) -> Result<Vec<PathBuf>, AsepriteError> {
    let root = canonical_root(asset_dir)?;
    let source = canonical_source(source)?;
    let mut visited = HashSet::new();
    let mut stack = HashSet::new();
    let mut inputs = BTreeSet::new();
    collect_recursive(&source, &root, 0, &mut visited, &mut stack, &mut inputs)?;
    inputs.remove(&source);
    Ok(inputs.into_iter().collect())
}

pub(crate) fn resolve_external_tilesets(
    document: &mut AsepriteDocument,
    source: &Path,
    asset_dir: &Path,
) -> Result<(), AsepriteError> {
    let root = canonical_root(asset_dir)?;
    let source = canonical_source(source)?;
    let mut stack = HashSet::from([source.clone()]);
    resolve_document(document, &source, &root, 0, &mut stack)
}

fn collect_recursive(
    source: &Path,
    root: &Path,
    depth: usize,
    visited: &mut HashSet<PathBuf>,
    stack: &mut HashSet<PathBuf>,
    inputs: &mut BTreeSet<PathBuf>,
) -> Result<(), AsepriteError> {
    ensure_depth(depth)?;
    if !stack.insert(source.to_path_buf()) {
        return Err(AsepriteError::Import(format!(
            "external Aseprite cycle includes '{}'",
            source.display()
        )));
    }
    if !visited.insert(source.to_path_buf()) {
        stack.remove(source);
        return Ok(());
    }
    insert_input(inputs, source.to_path_buf())?;
    let document = read_document(source)?;
    for link in document
        .tilesets
        .iter()
        .filter_map(|tileset| tileset.external)
    {
        let external = document
            .external_files
            .iter()
            .find(|entry| entry.id == link.external_file_id)
            .ok_or_else(|| {
                AsepriteError::Import(format!(
                    "external tileset references missing external-file id {}",
                    link.external_file_id
                ))
            })?;
        if !matches!(external.kind, ExternalFileKind::Tileset) {
            return Err(AsepriteError::Import(format!(
                "external-file id {} is not a tileset",
                external.id
            )));
        }
        let path = resolve_path(source, root, external)?;
        insert_input(inputs, path.clone())?;
        collect_recursive(&path, root, depth + 1, visited, stack, inputs)?;
    }
    stack.remove(source);
    Ok(())
}

fn resolve_document(
    document: &mut AsepriteDocument,
    source: &Path,
    root: &Path,
    depth: usize,
    stack: &mut HashSet<PathBuf>,
) -> Result<(), AsepriteError> {
    ensure_depth(depth)?;
    for index in 0..document.tilesets.len() {
        let Some(link) = document.tilesets[index].external else {
            continue;
        };
        let external = document
            .external_files
            .iter()
            .find(|entry| entry.id == link.external_file_id)
            .ok_or_else(|| {
                AsepriteError::Import(format!(
                    "tileset {} references missing external-file id {}",
                    document.tilesets[index].id, link.external_file_id
                ))
            })?;
        if !matches!(external.kind, ExternalFileKind::Tileset) {
            return Err(AsepriteError::Import(format!(
                "tileset {} references external-file id {} with the wrong type",
                document.tilesets[index].id, link.external_file_id
            )));
        }
        let external_path = resolve_path(source, root, external)?;
        if !stack.insert(external_path.clone()) {
            return Err(AsepriteError::Import(format!(
                "external Aseprite cycle includes '{}'",
                external_path.display()
            )));
        }
        let mut external_document = read_document(&external_path)?;
        resolve_document(
            &mut external_document,
            &external_path,
            root,
            depth + 1,
            stack,
        )?;
        stack.remove(&external_path);
        let external_tileset = external_document
            .tilesets
            .iter()
            .find(|tileset| tileset.id == link.tileset_id)
            .ok_or_else(|| {
                AsepriteError::Import(format!(
                    "external file '{}' has no tileset id {}",
                    external_path.display(),
                    link.tileset_id
                ))
            })?;
        merge_resolved_tileset(
            &mut document.tilesets[index],
            &external_document,
            external_tileset,
        )?;
    }
    Ok(())
}

fn merge_resolved_tileset(
    local: &mut Tileset,
    external_document: &AsepriteDocument,
    external: &Tileset,
) -> Result<(), AsepriteError> {
    if local.tile_count != external.tile_count
        || local.tile_width != external.tile_width
        || local.tile_height != external.tile_height
    {
        return Err(AsepriteError::Import(format!(
            "external tileset {} dimensions/count do not match local tileset {}",
            external.id, local.id
        )));
    }
    let image = external.image.as_ref().ok_or_else(|| {
        AsepriteError::Import(format!(
            "resolved external tileset {} has no embedded image",
            external.id
        ))
    })?;
    let rgba = crate::composite::decode_image(external_document, 0, image, false)?;
    local.image = Some(PixelImage {
        width: image.width,
        height: image.height,
        encoding: PixelEncoding::Srgb,
        pixels: rgba,
    });
    if local
        .tile_user_data
        .iter()
        .all(|data| data == &Default::default())
    {
        local.tile_user_data.clone_from(&external.tile_user_data);
    }
    Ok(())
}

fn resolve_path(
    source: &Path,
    root: &Path,
    external: &ExternalFile,
) -> Result<PathBuf, AsepriteError> {
    let parent = source.parent().ok_or_else(|| {
        AsepriteError::Import(format!(
            "source '{}' has no parent directory",
            source.display()
        ))
    })?;
    let candidate = parent.join(&external.name);
    let canonical = candidate
        .canonicalize()
        .map_err(|source| AsepriteError::Io {
            path: candidate.clone(),
            source,
        })?;
    if !canonical.starts_with(root) {
        return Err(AsepriteError::Import(format!(
            "external file '{}' escapes asset root '{}'",
            canonical.display(),
            root.display()
        )));
    }
    Ok(canonical)
}

fn canonical_root(asset_dir: &Path) -> Result<PathBuf, AsepriteError> {
    asset_dir
        .canonicalize()
        .map_err(|source| AsepriteError::Io {
            path: asset_dir.to_path_buf(),
            source,
        })
}

fn canonical_source(source: &Path) -> Result<PathBuf, AsepriteError> {
    source.canonicalize().map_err(|error| AsepriteError::Io {
        path: source.to_path_buf(),
        source: error,
    })
}

fn read_document(path: &Path) -> Result<AsepriteDocument, AsepriteError> {
    let bytes = fs::read(path).map_err(|source| AsepriteError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    decode_document(&bytes)
}

fn ensure_depth(depth: usize) -> Result<(), AsepriteError> {
    if depth > MAX_EXTERNAL_DEPTH {
        return Err(AsepriteError::Limit {
            message: format!("external-file depth exceeds {MAX_EXTERNAL_DEPTH}"),
        });
    }
    Ok(())
}

fn insert_input(inputs: &mut BTreeSet<PathBuf>, path: PathBuf) -> Result<(), AsepriteError> {
    inputs.insert(path);
    if inputs.len() > MAX_EXTERNAL_INPUTS {
        return Err(AsepriteError::Limit {
            message: format!("external-file count exceeds {MAX_EXTERNAL_INPUTS}"),
        });
    }
    Ok(())
}

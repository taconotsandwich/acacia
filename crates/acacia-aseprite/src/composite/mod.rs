mod blend;
mod color;

use std::collections::HashSet;

use crate::{
    AsepriteDocument, AsepriteError, BlendMode, Cel, CelContent, LayerKind, PixelImage, TilemapCel,
    Tileset,
};
use blend::{blend_pixel, multiply_opacity};
use color::decode_pixels;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CompositedFrame {
    pub(crate) rgba: Vec<u8>,
    pub(crate) duration_ms: u16,
}

pub(crate) fn decode_image(
    document: &AsepriteDocument,
    frame: usize,
    image: &PixelImage,
    background: bool,
) -> Result<Vec<u8>, AsepriteError> {
    color::decode_pixels_to_srgb(document, frame, image, background)
}

pub(crate) fn resolved_tilemap(
    document: &AsepriteDocument,
    frame: usize,
    layer: usize,
) -> Result<Option<&TilemapCel>, AsepriteError> {
    let Some(_) = document.frames.get(frame).and_then(|current| {
        current
            .cels
            .iter()
            .find(|cel| usize::from(cel.layer_index) == layer)
    }) else {
        return Ok(None);
    };
    let mut visited = HashSet::new();
    match resolve_content(document, frame, layer, &mut visited)? {
        CelContent::Tilemap(tilemap) => Ok(Some(tilemap)),
        CelContent::Image(_) => Err(AsepriteError::Import(format!(
            "tilemap layer {layer} resolves to image data in frame {frame}"
        ))),
        CelContent::Linked { .. } => unreachable!("linked content is resolved recursively"),
    }
}

pub(crate) fn composite_document(
    document: &AsepriteDocument,
) -> Result<Vec<CompositedFrame>, AsepriteError> {
    let parents = layer_parents(document)?;
    let mut frames = Vec::with_capacity(document.frames.len());
    for frame in 0..document.frames.len() {
        let mut rgba = if document.header.separate_group_compositing {
            render_children(document, &parents, frame, None)?
        } else {
            render_flat(document, &parents, frame)?
        };
        color::convert_document_to_srgb(&document.header.color_profile, &mut rgba)?;
        frames.push(CompositedFrame {
            rgba,
            duration_ms: document.frames[frame].duration_ms,
        });
    }
    Ok(frames)
}

fn render_flat(
    document: &AsepriteDocument,
    parents: &[Option<usize>],
    frame: usize,
) -> Result<Vec<u8>, AsepriteError> {
    let mut canvas = blank_canvas(document)?;
    let mut layers = document
        .layers
        .iter()
        .enumerate()
        .filter_map(|(index, layer)| (!matches!(layer.kind, LayerKind::Group)).then_some(index))
        .collect::<Vec<_>>();
    layers.sort_by_key(|index| layer_order(document, frame, *index));
    for index in layers {
        if !visible_in_hierarchy(document, parents, index) || document.layers[index].reference {
            continue;
        }
        let layer = &document.layers[index];
        let source = render_leaf(document, frame, index)?;
        composite_canvas(
            &mut canvas,
            &source,
            leaf_opacity(document, frame, index, layer.opacity),
            layer.blend_mode,
        );
    }
    Ok(canvas)
}

fn visible_in_hierarchy(
    document: &AsepriteDocument,
    parents: &[Option<usize>],
    mut layer: usize,
) -> bool {
    loop {
        if !document.layers[layer].visible {
            return false;
        }
        let Some(parent) = parents[layer] else {
            return true;
        };
        layer = parent;
    }
}

fn layer_parents(document: &AsepriteDocument) -> Result<Vec<Option<usize>>, AsepriteError> {
    let mut parents = vec![None; document.layers.len()];
    let mut groups: Vec<usize> = Vec::new();
    for (index, layer) in document.layers.iter().enumerate() {
        let level = usize::from(layer.child_level);
        groups.truncate(level);
        if level > groups.len() {
            return Err(AsepriteError::Import(format!(
                "layer {index} has invalid child level {level}"
            )));
        }
        parents[index] = level
            .checked_sub(1)
            .and_then(|parent_level| groups.get(parent_level))
            .copied();
        if matches!(layer.kind, LayerKind::Group) {
            if groups.len() != level {
                groups.truncate(level);
            }
            groups.push(index);
        }
    }
    Ok(parents)
}

fn render_children(
    document: &AsepriteDocument,
    parents: &[Option<usize>],
    frame: usize,
    parent: Option<usize>,
) -> Result<Vec<u8>, AsepriteError> {
    let mut canvas = blank_canvas(document)?;
    let mut children: Vec<(usize, usize)> = parents
        .iter()
        .enumerate()
        .filter_map(|(index, candidate)| (*candidate == parent).then_some(index))
        .enumerate()
        .collect();
    children.sort_by_key(|(order, index)| {
        let z_index = layer_z_index(document, frame, *index);
        (*order as i64 + i64::from(z_index), z_index)
    });
    for (_, index) in children {
        let layer = &document.layers[index];
        if !layer.visible || layer.reference {
            continue;
        }
        let (source, opacity) = match layer.kind {
            LayerKind::Group => (
                render_children(document, parents, frame, Some(index))?,
                layer.opacity,
            ),
            LayerKind::Image | LayerKind::Tilemap { .. } => (
                render_leaf(document, frame, index)?,
                leaf_opacity(document, frame, index, layer.opacity),
            ),
        };
        composite_canvas(&mut canvas, &source, opacity, layer.blend_mode);
    }
    Ok(canvas)
}

fn layer_order(document: &AsepriteDocument, frame: usize, layer: usize) -> (i64, i16) {
    let z_index = layer_z_index(document, frame, layer);
    (layer as i64 + i64::from(z_index), z_index)
}

fn layer_z_index(document: &AsepriteDocument, frame: usize, layer: usize) -> i16 {
    document.frames[frame]
        .cels
        .iter()
        .find(|cel| usize::from(cel.layer_index) == layer)
        .map_or(0, |cel| cel.z_index)
}

fn leaf_opacity(document: &AsepriteDocument, frame: usize, layer: usize, layer_opacity: u8) -> u8 {
    document.frames[frame]
        .cels
        .iter()
        .find(|cel| usize::from(cel.layer_index) == layer)
        .map_or(0, |cel| multiply_opacity(cel.opacity, layer_opacity))
}

fn render_leaf(
    document: &AsepriteDocument,
    frame: usize,
    layer: usize,
) -> Result<Vec<u8>, AsepriteError> {
    let mut canvas = blank_canvas(document)?;
    let Some(cel) = document.frames[frame]
        .cels
        .iter()
        .find(|cel| usize::from(cel.layer_index) == layer)
    else {
        return Ok(canvas);
    };
    let mut visited = HashSet::new();
    let content = resolve_content(document, frame, layer, &mut visited)?;
    match content {
        CelContent::Image(image) => {
            render_image_cel(document, frame, layer, cel, image, &mut canvas)?
        }
        CelContent::Tilemap(tilemap) => {
            render_tilemap_cel(document, frame, layer, cel, tilemap, &mut canvas)?;
        }
        CelContent::Linked { .. } => unreachable!("linked content is resolved recursively"),
    }
    Ok(canvas)
}

fn resolve_content<'a>(
    document: &'a AsepriteDocument,
    frame: usize,
    layer: usize,
    visited: &mut HashSet<(usize, usize)>,
) -> Result<&'a CelContent, AsepriteError> {
    if !visited.insert((frame, layer)) {
        return Err(AsepriteError::Import(format!(
            "linked-cel cycle at frame {frame}, layer {layer}"
        )));
    }
    let cel = document.frames[frame]
        .cels
        .iter()
        .find(|cel| usize::from(cel.layer_index) == layer)
        .ok_or_else(|| {
            AsepriteError::Import(format!(
                "linked cel target is absent at frame {frame}, layer {layer}"
            ))
        })?;
    match &cel.content {
        CelContent::Linked { frame_index } => {
            resolve_content(document, usize::from(*frame_index), layer, visited)
        }
        content => Ok(content),
    }
}

fn render_image_cel(
    document: &AsepriteDocument,
    frame: usize,
    layer: usize,
    cel: &Cel,
    image: &PixelImage,
    canvas: &mut [u8],
) -> Result<(), AsepriteError> {
    let source = decode_pixels(document, frame, image, document.layers[layer].background)?;
    let (x, y, width, height) =
        if let (true, Some(bounds)) = (document.layers[layer].reference, cel.precise_bounds) {
            (
                bounds.x.round() as i32,
                bounds.y.round() as i32,
                bounds.width.round().max(0.0) as u32,
                bounds.height.round().max(0.0) as u32,
            )
        } else {
            (
                i32::from(cel.x),
                i32::from(cel.y),
                image.width,
                image.height,
            )
        };
    if width == 0 || height == 0 {
        return Ok(());
    }
    blit_scaled(
        canvas,
        document.header.width,
        document.header.height,
        &source,
        image.width,
        image.height,
        x,
        y,
        width,
        height,
    );
    Ok(())
}

fn render_tilemap_cel(
    document: &AsepriteDocument,
    frame: usize,
    layer: usize,
    cel: &Cel,
    tilemap: &TilemapCel,
    canvas: &mut [u8],
) -> Result<(), AsepriteError> {
    let LayerKind::Tilemap { tileset_id } = document.layers[layer].kind else {
        return Err(AsepriteError::Import(format!(
            "image layer {layer} contains a tilemap cel"
        )));
    };
    let tileset = document
        .tilesets
        .iter()
        .find(|tileset| tileset.id == tileset_id)
        .ok_or_else(|| AsepriteError::Import(format!("missing tileset id {tileset_id}")))?;
    if !tileset.empty_tile_is_zero {
        return Err(AsepriteError::Import(format!(
            "tileset {} does not use the current zero-empty tile representation",
            tileset.id
        )));
    }
    let image = tileset.image.as_ref().ok_or_else(|| {
        AsepriteError::Import(format!("external tileset {} was not resolved", tileset.id))
    })?;
    let pixels = decode_pixels(document, frame, image, false)?;
    for tile_y in 0..tilemap.height {
        for tile_x in 0..tilemap.width {
            let index = (tile_y * tilemap.width + tile_x) as usize;
            let cell = tilemap.cells[index];
            if cell.tile_id == 0 {
                continue;
            }
            let tile_index = cell.tile_id;
            if tile_index >= tileset.tile_count {
                return Err(AsepriteError::Import(format!(
                    "tilemap layer {layer} references tile {} outside tileset {}",
                    cell.tile_id, tileset.id
                )));
            }
            blit_tile(
                canvas,
                document.header.width,
                document.header.height,
                &pixels,
                tileset,
                tile_index,
                i64::from(cel.x) + i64::from(tile_x) * i64::from(tileset.tile_width),
                i64::from(cel.y) + i64::from(tile_y) * i64::from(tileset.tile_height),
                cell.flip_x,
                cell.flip_y,
                cell.diagonal_flip,
            );
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn blit_tile(
    destination: &mut [u8],
    destination_width: u32,
    destination_height: u32,
    source: &[u8],
    tileset: &Tileset,
    tile_index: u32,
    destination_x: i64,
    destination_y: i64,
    flip_x: bool,
    flip_y: bool,
    diagonal: bool,
) {
    let width = u32::from(tileset.tile_width);
    let height = u32::from(tileset.tile_height);
    let source_y_offset = tile_index * height;
    let diagonal_size = width.min(height);
    for output_y in 0..height {
        for output_x in 0..width {
            let dx = destination_x + i64::from(output_x);
            let dy = destination_y + i64::from(output_y);
            if dx < 0
                || dy < 0
                || dx >= i64::from(destination_width)
                || dy >= i64::from(destination_height)
            {
                continue;
            }
            let mut source_x = if flip_x {
                width - 1 - output_x
            } else {
                output_x
            };
            let mut source_y = if flip_y {
                height - 1 - output_y
            } else {
                output_y
            };
            if diagonal {
                std::mem::swap(&mut source_x, &mut source_y);
            }
            let destination_index = ((dy as u32 * destination_width + dx as u32) * 4) as usize;
            if diagonal && (source_x >= diagonal_size || source_y >= diagonal_size) {
                destination[destination_index..destination_index + 4].fill(0);
                continue;
            }
            let source_index = (((source_y_offset + source_y) * width + source_x) * 4) as usize;
            destination[destination_index..destination_index + 4]
                .copy_from_slice(&source[source_index..source_index + 4]);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn blit_scaled(
    destination: &mut [u8],
    destination_width: u32,
    destination_height: u32,
    source: &[u8],
    source_width: u32,
    source_height: u32,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) {
    let start_x = (-i64::from(x)).max(0).min(i64::from(width)) as u32;
    let start_y = (-i64::from(y)).max(0).min(i64::from(height)) as u32;
    let end_x = (i64::from(destination_width) - i64::from(x))
        .max(0)
        .min(i64::from(width)) as u32;
    let end_y = (i64::from(destination_height) - i64::from(y))
        .max(0)
        .min(i64::from(height)) as u32;
    for output_y in start_y..end_y {
        for output_x in start_x..end_x {
            let dx = x + output_x as i32;
            let dy = y + output_y as i32;
            let source_x =
                (u64::from(output_x) * u64::from(source_width) / u64::from(width)) as u32;
            let source_y =
                (u64::from(output_y) * u64::from(source_height) / u64::from(height)) as u32;
            let source_index = ((source_y * source_width + source_x) * 4) as usize;
            let destination_index = ((dy as u32 * destination_width + dx as u32) * 4) as usize;
            destination[destination_index..destination_index + 4]
                .copy_from_slice(&source[source_index..source_index + 4]);
        }
    }
}

fn composite_canvas(destination: &mut [u8], source: &[u8], opacity: u8, mode: BlendMode) {
    for (destination, source) in destination
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(source.as_chunks::<4>().0)
    {
        blend_pixel(
            destination,
            [source[0], source[1], source[2], source[3]],
            opacity,
            mode,
        );
    }
}

fn blank_canvas(document: &AsepriteDocument) -> Result<Vec<u8>, AsepriteError> {
    let length = u64::from(document.header.width)
        .checked_mul(u64::from(document.header.height))
        .and_then(|pixels| pixels.checked_mul(4))
        .and_then(|bytes| usize::try_from(bytes).ok())
        .ok_or_else(|| AsepriteError::Limit {
            message: "canvas byte count overflow".to_string(),
        })?;
    Ok(vec![0; length])
}

#[cfg(test)]
#[path = "../tests/composite/mod.rs"]
mod tests;

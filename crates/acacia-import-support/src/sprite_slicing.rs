//! Slicing helpers shared by image and atlas importers.
//!
//! Each public entry point takes already-decoded RGBA8 bytes plus the
//! complete sprite settings, and returns a [`Vec<SpriteEmission>`]. The
//! caller is responsible for turning emissions into `ImportOutput` records.

use std::collections::VecDeque;

use acacia_render2d::rect2::Rect2;
use glam::Vec2;

use crate::sprite_settings::{FrameEntry, SpriteMode, SpriteSettings};

/// One slice produced by a slicing strategy. The `id_basis` field is what
/// `subasset_id` will hash — preferring an authored `id` over an authored
/// `name` so renames don't break handles when an `id` is pinned.
#[derive(Debug, Clone)]
pub struct SpriteEmission {
    /// Stable basis the importer hashes into a subasset id. Either an
    /// authored `id` field or a derived name (e.g. `tile_0_3`).
    pub id_basis: String,
    /// Human-readable name surfaced in the atlas metadata.
    pub name: String,
    pub rect: Rect2,
    pub trim_rect: Option<Rect2>,
    pub pivot: Vec2,
    pub border: Option<[f32; 4]>,
    pub mesh: Option<EmittedMesh>,
    pub physics: Option<Vec<Vec<[f32; 2]>>>,
}

/// CPU-side triangulated mesh emitted by the polygon slicer.
#[derive(Debug, Clone)]
pub struct EmittedMesh {
    pub vertices: Vec<[f32; 2]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u16>,
}

/// Produce a list of sprite emissions for the given settings against
/// the supplied RGBA8 image data.
pub fn slice_sprites(
    width: u32,
    height: u32,
    rgba: &[u8],
    settings: &SpriteSettings,
) -> Result<Vec<SpriteEmission>, String> {
    match settings.mode {
        SpriteMode::Single => Ok(vec![single_sprite(width, height, settings)]),
        SpriteMode::Grid => grid_sprites(width, height, settings),
        SpriteMode::Manual => manual_sprites(width, height, settings),
        SpriteMode::Polygon => polygon_sprites(width, height, settings),
        SpriteMode::Automatic => automatic_sprites(width, height, rgba, settings),
    }
}

fn pivot_from(settings: &SpriteSettings) -> Vec2 {
    let p = settings.pivot;
    Vec2::new(p[0], p[1])
}

fn single_sprite(width: u32, height: u32, settings: &SpriteSettings) -> SpriteEmission {
    let rect = Rect2::new(Vec2::ZERO, Vec2::new(width as f32, height as f32));
    SpriteEmission {
        id_basis: "single".to_string(),
        name: "single".to_string(),
        rect,
        trim_rect: None,
        pivot: pivot_from(settings),
        border: Some(settings.border),
        mesh: None,
        physics: None,
    }
}

fn grid_sprites(
    width: u32,
    height: u32,
    settings: &SpriteSettings,
) -> Result<Vec<SpriteEmission>, String> {
    let grid = &settings.grid;
    let cell = grid.cell_size;
    let padding = grid.padding;
    let offset = grid.offset;
    let prefix = &grid.name_prefix;

    if cell[0] == 0 || cell[1] == 0 {
        return Err("grid cell_size must be positive on both axes".to_string());
    }

    let pivot = pivot_from(settings);
    let border = Some(settings.border);
    let stride_x = cell[0]
        .checked_add(padding)
        .ok_or_else(|| "grid x stride overflows u32".to_string())?;
    let stride_y = cell[1]
        .checked_add(padding)
        .ok_or_else(|| "grid y stride overflows u32".to_string())?;
    let columns = grid_axis_count(width, offset[0], cell[0], stride_x)?;
    let rows = grid_axis_count(height, offset[1], cell[1], stride_y)?;
    let emission_count = columns
        .checked_mul(rows)
        .ok_or_else(|| "grid emission count overflows u32".to_string())?;
    let capacity = usize::try_from(emission_count)
        .map_err(|_| "grid emission count does not fit usize".to_string())?;
    let mut emissions = Vec::new();
    emissions
        .try_reserve_exact(capacity)
        .map_err(|error| format!("grid emission allocation failed: {error}"))?;

    for row in 0..rows {
        let y = checked_grid_position(offset[1], row, stride_y, "y")?;
        let end_y = y
            .checked_add(cell[1])
            .ok_or_else(|| "grid y endpoint overflows u32".to_string())?;
        for col in 0..columns {
            let x = checked_grid_position(offset[0], col, stride_x, "x")?;
            let end_x = x
                .checked_add(cell[0])
                .ok_or_else(|| "grid x endpoint overflows u32".to_string())?;
            let rect = Rect2::new(
                Vec2::new(x as f32, y as f32),
                Vec2::new(end_x as f32, end_y as f32),
            );
            let name = format!("{prefix}_{row}_{col}");
            emissions.push(SpriteEmission {
                id_basis: name.clone(),
                name,
                rect,
                trim_rect: None,
                pivot,
                border,
                mesh: None,
                physics: None,
            });
        }
    }
    Ok(emissions)
}

fn grid_axis_count(extent: u32, offset: u32, cell: u32, stride: u32) -> Result<u32, String> {
    let available = match extent.checked_sub(offset) {
        Some(available) => available,
        None => return Ok(0),
    };
    let remaining = match available.checked_sub(cell) {
        Some(remaining) => remaining,
        None => return Ok(0),
    };
    (remaining / stride)
        .checked_add(1)
        .ok_or_else(|| "grid axis count overflows u32".to_string())
}

fn checked_grid_position(offset: u32, index: u32, stride: u32, axis: &str) -> Result<u32, String> {
    let delta = index
        .checked_mul(stride)
        .ok_or_else(|| format!("grid {axis} position multiplication overflows u32"))?;
    offset
        .checked_add(delta)
        .ok_or_else(|| format!("grid {axis} position overflows u32"))
}

fn manual_sprites(
    width: u32,
    height: u32,
    settings: &SpriteSettings,
) -> Result<Vec<SpriteEmission>, String> {
    if settings.frames.is_empty() {
        return Err("manual mode requires at least one frame".to_string());
    }
    let mut out = Vec::new();
    out.try_reserve_exact(settings.frames.len())
        .map_err(|error| format!("manual frame allocation failed: {error}"))?;
    for frame in &settings.frames {
        out.push(emission_from_frame(frame, width, height)?);
    }
    Ok(out)
}

fn emission_from_frame(
    frame: &FrameEntry,
    width: u32,
    height: u32,
) -> Result<SpriteEmission, String> {
    let end_x = frame.rect[0]
        .checked_add(frame.rect[2])
        .ok_or_else(|| format!("manual frame '{}' x endpoint overflows u32", frame.name))?;
    let end_y = frame.rect[1]
        .checked_add(frame.rect[3])
        .ok_or_else(|| format!("manual frame '{}' y endpoint overflows u32", frame.name))?;
    if end_x > width || end_y > height {
        return Err(format!(
            "manual frame '{}' rect ends at {end_x}x{end_y}, outside image {width}x{height}",
            frame.name
        ));
    }
    let rect = Rect2::new(
        Vec2::new(frame.rect[0] as f32, frame.rect[1] as f32),
        Vec2::new(end_x as f32, end_y as f32),
    );
    let mesh = if frame.outline.is_empty() {
        None
    } else {
        Some(triangulate_outline(&frame.outline, rect)?)
    };
    Ok(SpriteEmission {
        id_basis: frame.id.clone(),
        name: frame.name.clone(),
        rect,
        trim_rect: None,
        pivot: Vec2::new(frame.pivot[0], frame.pivot[1]),
        border: Some(frame.border),
        mesh,
        physics: (!frame.physics.is_empty()).then(|| frame.physics.clone()),
    })
}

fn polygon_sprites(
    width: u32,
    height: u32,
    settings: &SpriteSettings,
) -> Result<Vec<SpriteEmission>, String> {
    let polygon = &settings.polygon;
    let rect = Rect2::new(Vec2::ZERO, Vec2::new(width as f32, height as f32));
    let pivot = pivot_from(settings);
    let border = Some(settings.border);

    let mesh = if polygon.outline.is_empty() {
        regular_polygon_mesh(rect, polygon.sides)?
    } else {
        triangulate_outline(&polygon.outline, rect)?
    };

    Ok(vec![SpriteEmission {
        id_basis: "polygon".to_string(),
        name: "polygon".to_string(),
        rect,
        trim_rect: None,
        pivot,
        border,
        mesh: Some(mesh),
        physics: None,
    }])
}

fn regular_polygon_mesh(rect: Rect2, sides: u32) -> Result<EmittedMesh, String> {
    if !(3..=u32::from(u16::MAX)).contains(&sides) {
        return Err(format!("polygon sides must be in 3..=65535, got {sides}"));
    }
    let size = rect.size();
    let center = rect.center();
    let radius_x = size.x * 0.5;
    let radius_y = size.y * 0.5;
    let capacity =
        usize::try_from(sides).map_err(|_| "polygon side count does not fit usize".to_string())?;
    let mut outline = Vec::new();
    outline
        .try_reserve_exact(capacity)
        .map_err(|error| format!("polygon outline allocation failed: {error}"))?;
    // Start at the top (-Y) and walk clockwise. Earcutr accepts either winding
    // for the outer ring; we keep CCW (mathematical) which is positive area.
    for i in 0..sides {
        let theta = (i as f32 / sides as f32) * std::f32::consts::TAU + std::f32::consts::FRAC_PI_2;
        let x = center.x + radius_x * theta.cos();
        let y = center.y + radius_y * theta.sin();
        outline.push([x, y]);
    }
    triangulate_outline(&[outline], rect)
}

fn triangulate_outline(outlines: &[Vec<[f32; 2]>], rect: Rect2) -> Result<EmittedMesh, String> {
    if outlines.is_empty() {
        return Err("polygon outline must contain at least one loop".to_string());
    }
    if outlines.iter().any(|points| points.len() < 3) {
        return Err("every polygon outline loop must contain at least three vertices".to_string());
    }
    if outlines
        .iter()
        .flatten()
        .flatten()
        .any(|coordinate| !coordinate.is_finite())
    {
        return Err("polygon outline coordinates must be finite".to_string());
    }
    let point_count = outlines.iter().try_fold(0usize, |total, points| {
        total
            .checked_add(points.len())
            .ok_or_else(|| "polygon vertex count overflows usize".to_string())
    })?;
    if point_count > usize::from(u16::MAX) {
        return Err(format!(
            "polygon outline has {point_count} vertices, maximum is 65535"
        ));
    }
    let coordinate_count = point_count
        .checked_mul(2)
        .ok_or_else(|| "polygon coordinate count overflows usize".to_string())?;
    let mut flat: Vec<f64> = Vec::new();
    flat.try_reserve_exact(coordinate_count)
        .map_err(|error| format!("polygon coordinate allocation failed: {error}"))?;
    let mut hole_indices: Vec<usize> = Vec::new();
    let hole_count = outlines
        .len()
        .checked_sub(1)
        .ok_or_else(|| "polygon hole count underflows usize".to_string())?;
    hole_indices
        .try_reserve_exact(hole_count)
        .map_err(|error| format!("polygon hole allocation failed: {error}"))?;
    for (loop_idx, loop_points) in outlines.iter().enumerate() {
        if loop_idx > 0 {
            hole_indices.push(flat.len() / 2);
        }
        for p in loop_points {
            flat.push(p[0] as f64);
            flat.push(p[1] as f64);
        }
    }
    let triangles = earcutr::earcut(&flat, &hole_indices, 2)
        .map_err(|err| format!("polygon triangulation failed: {err}"))?;
    if triangles.is_empty() {
        return Err("polygon triangulation produced no triangles".to_string());
    }

    let vertices: Vec<[f32; 2]> = flat
        .as_chunks::<2>()
        .0
        .iter()
        .map(|chunk| [chunk[0] as f32, chunk[1] as f32])
        .collect();
    // UVs map vertex pixel-coords linearly into the sprite rect.
    let size = rect.size();
    let uvs: Vec<[f32; 2]> = vertices
        .iter()
        .map(|v| {
            let u = if size.x > 0.0 {
                (v[0] - rect.min.x) / size.x
            } else {
                0.0
            };
            let w = if size.y > 0.0 {
                (v[1] - rect.min.y) / size.y
            } else {
                0.0
            };
            [u, w]
        })
        .collect();
    let indices: Result<Vec<u16>, String> = triangles
        .iter()
        .map(|&idx| {
            u16::try_from(idx)
                .map_err(|_| format!("polygon triangulation index {idx} exceeds u16 max"))
        })
        .collect();
    Ok(EmittedMesh {
        vertices,
        uvs,
        indices: indices?,
    })
}

fn automatic_sprites(
    width: u32,
    height: u32,
    rgba: &[u8],
    settings: &SpriteSettings,
) -> Result<Vec<SpriteEmission>, String> {
    let auto = &settings.automatic;
    let min_alpha = auto.min_alpha;
    let trim = auto.trim;

    let pixel_count = checked_pixel_count(width, height)?;
    let expected_bytes = pixel_count
        .checked_mul(4)
        .ok_or_else(|| "automatic mode RGBA byte count overflows usize".to_string())?;
    if rgba.len() != expected_bytes {
        return Err(format!(
            "automatic mode: rgba buffer length {} does not match {}x{}x4 = {}",
            rgba.len(),
            width,
            height,
            expected_bytes
        ));
    }

    let pivot = pivot_from(settings);
    let border = Some(settings.border);

    // 4-connected flood-fill over alpha > threshold.
    let mut visited = Vec::new();
    visited
        .try_reserve_exact(pixel_count)
        .map_err(|error| format!("automatic visited allocation failed: {error}"))?;
    visited.resize(pixel_count, false);
    let mut emissions = Vec::new();
    let mut index = 0u32;
    for py in 0..height {
        for px in 0..width {
            let idx = checked_pixel_index(width, px, py)?;
            if visited[idx] {
                continue;
            }
            let alpha = rgba[checked_alpha_index(idx)?];
            if alpha < min_alpha {
                visited[idx] = true;
                continue;
            }
            let (min, max) =
                flood_fill_bounds(width, height, rgba, &mut visited, px, py, min_alpha)?;
            let max_x = max[0]
                .checked_add(1)
                .ok_or_else(|| "automatic region x endpoint overflows u32".to_string())?;
            let max_y = max[1]
                .checked_add(1)
                .ok_or_else(|| "automatic region y endpoint overflows u32".to_string())?;
            let outer_rect = Rect2::new(
                Vec2::new(min[0] as f32, min[1] as f32),
                Vec2::new(max_x as f32, max_y as f32),
            );
            let trim_rect = if trim { Some(outer_rect) } else { None };
            let name = format!("region_{index}");
            emissions
                .try_reserve(1)
                .map_err(|error| format!("automatic emission allocation failed: {error}"))?;
            emissions.push(SpriteEmission {
                id_basis: name.clone(),
                name,
                rect: outer_rect,
                trim_rect,
                pivot,
                border,
                mesh: None,
                physics: None,
            });
            index = index
                .checked_add(1)
                .ok_or_else(|| "automatic region counter overflows u32".to_string())?;
        }
    }
    Ok(emissions)
}

fn checked_pixel_count(width: u32, height: u32) -> Result<usize, String> {
    let width = usize::try_from(width).map_err(|_| "image width does not fit usize".to_string())?;
    let height =
        usize::try_from(height).map_err(|_| "image height does not fit usize".to_string())?;
    width
        .checked_mul(height)
        .ok_or_else(|| "image pixel count overflows usize".to_string())
}

fn checked_pixel_index(width: u32, x: u32, y: u32) -> Result<usize, String> {
    let width = usize::try_from(width).map_err(|_| "image width does not fit usize".to_string())?;
    let x = usize::try_from(x).map_err(|_| "pixel x does not fit usize".to_string())?;
    let y = usize::try_from(y).map_err(|_| "pixel y does not fit usize".to_string())?;
    y.checked_mul(width)
        .and_then(|row| row.checked_add(x))
        .ok_or_else(|| "pixel index overflows usize".to_string())
}

fn checked_alpha_index(pixel_index: usize) -> Result<usize, String> {
    pixel_index
        .checked_mul(4)
        .and_then(|offset| offset.checked_add(3))
        .ok_or_else(|| "RGBA alpha index overflows usize".to_string())
}

fn flood_fill_bounds(
    width: u32,
    height: u32,
    rgba: &[u8],
    visited: &mut [bool],
    start_x: u32,
    start_y: u32,
    min_alpha: u8,
) -> Result<([u32; 2], [u32; 2]), String> {
    let mut min = [start_x, start_y];
    let mut max = [start_x, start_y];
    let mut queue: VecDeque<(u32, u32)> = VecDeque::new();
    queue
        .try_reserve(1)
        .map_err(|error| format!("automatic flood queue allocation failed: {error}"))?;
    queue.push_back((start_x, start_y));
    visited[checked_pixel_index(width, start_x, start_y)?] = true;
    while let Some((x, y)) = queue.pop_front() {
        if x < min[0] {
            min[0] = x;
        }
        if y < min[1] {
            min[1] = y;
        }
        if x > max[0] {
            max[0] = x;
        }
        if y > max[1] {
            max[1] = y;
        }
        let right = x
            .checked_add(1)
            .filter(|next| *next < width)
            .map(|next| (next, y));
        let down = y
            .checked_add(1)
            .filter(|next| *next < height)
            .map(|next| (x, next));
        let neighbours = [
            x.checked_sub(1).map(|next| (next, y)),
            right,
            y.checked_sub(1).map(|next| (x, next)),
            down,
        ];
        for (nx, ny) in neighbours.into_iter().flatten() {
            let nidx = checked_pixel_index(width, nx, ny)?;
            if visited[nidx] {
                continue;
            }
            let alpha = rgba[checked_alpha_index(nidx)?];
            if alpha < min_alpha {
                visited[nidx] = true;
                continue;
            }
            visited[nidx] = true;
            queue
                .try_reserve(1)
                .map_err(|error| format!("automatic flood queue allocation failed: {error}"))?;
            queue.push_back((nx, ny));
        }
    }
    Ok((min, max))
}

#[cfg(test)]
#[path = "tests/sprite_slicing/mod.rs"]
mod tests;

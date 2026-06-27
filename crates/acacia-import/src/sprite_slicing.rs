//! Slicing helpers shared by the `ImageImporter` (PNG + sidecar) and the
//! `.spriteatlas` importer.
//!
//! Each public entry point takes already-decoded RGBA8 bytes plus the
//! resolved sidecar settings, and returns a [`Vec<SpriteEmission>`]. The
//! caller is responsible for turning emissions into `ImportOutput` records.

use std::collections::VecDeque;

use acacia_render2d::rect2::Rect2;
use glam::Vec2;

use crate::sprite_settings::{FrameEntry, ResolvedSpriteSettings, SpriteMode};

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

/// Default pivot when neither the sidecar nor a per-frame override supplies
/// one. Centred — matches Unity's default new-sprite pivot.
pub const DEFAULT_PIVOT: [f32; 2] = [0.5, 0.5];

/// Produce a list of sprite emissions for the given resolved settings against
/// the supplied RGBA8 image data.
pub fn slice_sprites(
    width: u32,
    height: u32,
    rgba: &[u8],
    settings: &ResolvedSpriteSettings,
) -> Result<Vec<SpriteEmission>, String> {
    let mode = settings.sprite.mode.unwrap_or(SpriteMode::Single);
    match mode {
        SpriteMode::Single => Ok(vec![single_sprite(width, height, settings)]),
        SpriteMode::Grid => grid_sprites(width, height, settings),
        SpriteMode::Manual => manual_sprites(settings),
        SpriteMode::Polygon => polygon_sprites(width, height, settings),
        SpriteMode::Automatic => automatic_sprites(width, height, rgba, settings),
    }
}

fn default_pivot_from(settings: &ResolvedSpriteSettings) -> Vec2 {
    let p = settings.sprite.pivot.unwrap_or(DEFAULT_PIVOT);
    Vec2::new(p[0], p[1])
}

fn default_border_from(settings: &ResolvedSpriteSettings) -> Option<[f32; 4]> {
    settings.sprite.border
}

fn single_sprite(width: u32, height: u32, settings: &ResolvedSpriteSettings) -> SpriteEmission {
    let rect = Rect2::new(Vec2::ZERO, Vec2::new(width as f32, height as f32));
    SpriteEmission {
        id_basis: "single".to_string(),
        name: "single".to_string(),
        rect,
        trim_rect: None,
        pivot: default_pivot_from(settings),
        border: default_border_from(settings),
        mesh: None,
        physics: None,
    }
}

fn grid_sprites(
    width: u32,
    height: u32,
    settings: &ResolvedSpriteSettings,
) -> Result<Vec<SpriteEmission>, String> {
    let grid = settings.sprite.grid.clone().unwrap_or_default();
    let cell = grid
        .cell_size
        .ok_or_else(|| "grid mode requires [sprite.grid] cell_size".to_string())?;
    let padding = grid.padding.unwrap_or(0);
    let offset = grid.offset.unwrap_or([0, 0]);
    let prefix = grid.name_prefix.unwrap_or_else(|| "tile".to_string());

    if cell[0] == 0 || cell[1] == 0 {
        return Err("grid cell_size must be positive on both axes".to_string());
    }

    let pivot = default_pivot_from(settings);
    let border = default_border_from(settings);
    let mut emissions = Vec::new();
    let stride_x = cell[0] + padding;
    let stride_y = cell[1] + padding;
    let mut row = 0u32;
    let mut y = offset[1];
    while y + cell[1] <= height {
        let mut col = 0u32;
        let mut x = offset[0];
        while x + cell[0] <= width {
            let rect = Rect2::new(
                Vec2::new(x as f32, y as f32),
                Vec2::new((x + cell[0]) as f32, (y + cell[1]) as f32),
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
            x += stride_x;
            col += 1;
        }
        y += stride_y;
        row += 1;
    }
    Ok(emissions)
}

fn manual_sprites(settings: &ResolvedSpriteSettings) -> Result<Vec<SpriteEmission>, String> {
    if settings.sprite.frames.is_empty() {
        return Err("manual mode requires at least one [[sprite.frames]] entry".to_string());
    }
    let default_pivot = default_pivot_from(settings);
    let default_border = default_border_from(settings);
    let mut out = Vec::with_capacity(settings.sprite.frames.len());
    for (index, frame) in settings.sprite.frames.iter().enumerate() {
        out.push(emission_from_frame(
            frame,
            index,
            default_pivot,
            default_border,
        )?);
    }
    Ok(out)
}

fn emission_from_frame(
    frame: &FrameEntry,
    index: usize,
    default_pivot: Vec2,
    default_border: Option<[f32; 4]>,
) -> Result<SpriteEmission, String> {
    let rect = Rect2::new(
        Vec2::new(frame.rect[0] as f32, frame.rect[1] as f32),
        Vec2::new(
            (frame.rect[0] + frame.rect[2]) as f32,
            (frame.rect[1] + frame.rect[3]) as f32,
        ),
    );
    let name = frame
        .name
        .clone()
        .unwrap_or_else(|| format!("frame_{index}"));
    let id_basis = frame.id.clone().unwrap_or_else(|| {
        frame
            .name
            .clone()
            .unwrap_or_else(|| format!("frame_{index}"))
    });
    let pivot = frame
        .pivot
        .map(|p| Vec2::new(p[0], p[1]))
        .unwrap_or(default_pivot);
    let border = frame.border.or(default_border);
    let mesh = if let Some(outlines) = frame.outline.as_ref() {
        Some(triangulate_outline(outlines, rect)?)
    } else {
        None
    };
    Ok(SpriteEmission {
        id_basis,
        name,
        rect,
        trim_rect: None,
        pivot,
        border,
        mesh,
        physics: frame.physics.clone(),
    })
}

fn polygon_sprites(
    width: u32,
    height: u32,
    settings: &ResolvedSpriteSettings,
) -> Result<Vec<SpriteEmission>, String> {
    let polygon = settings.sprite.polygon.clone().unwrap_or_default();
    let rect = Rect2::new(Vec2::ZERO, Vec2::new(width as f32, height as f32));
    let pivot = default_pivot_from(settings);
    let border = default_border_from(settings);

    let mesh = match polygon.sides {
        Some(sides) if sides >= 3 => regular_polygon_mesh(rect, sides)?,
        _ => {
            let outlines = polygon.outline.ok_or_else(|| {
                "polygon mode requires either [sprite.polygon] sides>=3 or outline".to_string()
            })?;
            triangulate_outline(&outlines, rect)?
        }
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
    if sides < 3 {
        return Err(format!("polygon sides must be >= 3, got {sides}"));
    }
    let size = rect.size();
    let center = rect.center();
    let radius_x = size.x * 0.5;
    let radius_y = size.y * 0.5;
    let mut outline = Vec::with_capacity(sides as usize);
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
    let mut flat: Vec<f64> = Vec::new();
    let mut hole_indices: Vec<usize> = Vec::new();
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
        .chunks_exact(2)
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
    settings: &ResolvedSpriteSettings,
) -> Result<Vec<SpriteEmission>, String> {
    let auto = settings.sprite.automatic.clone().unwrap_or_default();
    let min_alpha = auto.min_alpha.unwrap_or(1);
    let trim = auto.trim.unwrap_or(true);

    if rgba.len() != (width as usize * height as usize * 4) {
        return Err(format!(
            "automatic mode: rgba buffer length {} does not match {}x{}x4 = {}",
            rgba.len(),
            width,
            height,
            width as usize * height as usize * 4
        ));
    }

    let pivot = default_pivot_from(settings);
    let border = default_border_from(settings);

    // 4-connected flood-fill over alpha > threshold.
    let mut visited = vec![false; (width * height) as usize];
    let mut emissions = Vec::new();
    let mut index = 0u32;
    for py in 0..height {
        for px in 0..width {
            let idx = (py * width + px) as usize;
            if visited[idx] {
                continue;
            }
            let alpha = rgba[idx * 4 + 3];
            if alpha < min_alpha {
                visited[idx] = true;
                continue;
            }
            let (min, max) =
                flood_fill_bounds(width, height, rgba, &mut visited, px, py, min_alpha);
            let outer_rect = Rect2::new(
                Vec2::new(min[0] as f32, min[1] as f32),
                Vec2::new((max[0] + 1) as f32, (max[1] + 1) as f32),
            );
            let trim_rect = if trim { Some(outer_rect) } else { None };
            let name = format!("region_{index}");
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
            index += 1;
        }
    }
    Ok(emissions)
}

fn flood_fill_bounds(
    width: u32,
    height: u32,
    rgba: &[u8],
    visited: &mut [bool],
    start_x: u32,
    start_y: u32,
    min_alpha: u8,
) -> ([u32; 2], [u32; 2]) {
    let mut min = [start_x, start_y];
    let mut max = [start_x, start_y];
    let mut queue: VecDeque<(u32, u32)> = VecDeque::new();
    queue.push_back((start_x, start_y));
    visited[(start_y * width + start_x) as usize] = true;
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
        // 4-connected neighbours.
        let neighbours = [
            (x.wrapping_sub(1), y, x > 0),
            (x + 1, y, x + 1 < width),
            (x, y.wrapping_sub(1), y > 0),
            (x, y + 1, y + 1 < height),
        ];
        for (nx, ny, in_bounds) in neighbours {
            if !in_bounds {
                continue;
            }
            let nidx = (ny * width + nx) as usize;
            if visited[nidx] {
                continue;
            }
            let alpha = rgba[nidx * 4 + 3];
            if alpha < min_alpha {
                visited[nidx] = true;
                continue;
            }
            visited[nidx] = true;
            queue.push_back((nx, ny));
        }
    }
    (min, max)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sprite_settings::SpriteImportSettings;

    fn settings_from(toml_str: &str) -> ResolvedSpriteSettings {
        let parsed: SpriteImportSettings = toml::from_str(toml_str).expect("parse");
        parsed.resolve_for_profile("desktop")
    }

    #[test]
    fn single_mode_emits_one_full_rect() {
        let s = settings_from(
            r#"
[sprite]
mode = "single"
"#,
        );
        let out = slice_sprites(32, 24, &vec![0; 32 * 24 * 4], &s).expect("slice");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].rect, Rect2::new(Vec2::ZERO, Vec2::new(32.0, 24.0)));
    }

    #[test]
    fn grid_mode_enumerates_cells() {
        let s = settings_from(
            r#"
[sprite]
mode = "grid"
[sprite.grid]
cell_size = [16, 16]
"#,
        );
        let out = slice_sprites(32, 16, &vec![0; 32 * 16 * 4], &s).expect("slice");
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].rect, Rect2::new(Vec2::ZERO, Vec2::new(16.0, 16.0)));
        assert_eq!(
            out[1].rect,
            Rect2::new(Vec2::new(16.0, 0.0), Vec2::new(32.0, 16.0))
        );
    }

    #[test]
    fn manual_mode_uses_frame_table() {
        let s = settings_from(
            r#"
[sprite]
mode = "manual"
[[sprite.frames]]
id = "a"
name = "a"
rect = [0, 0, 8, 8]
[[sprite.frames]]
name = "b"
rect = [8, 0, 8, 8]
"#,
        );
        let out = slice_sprites(16, 8, &vec![0; 16 * 8 * 4], &s).expect("slice");
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].id_basis, "a");
        assert_eq!(out[1].id_basis, "b");
    }

    #[test]
    fn polygon_sides_produces_triangulated_mesh() {
        let s = settings_from(
            r#"
[sprite]
mode = "polygon"
[sprite.polygon]
sides = 6
"#,
        );
        let out = slice_sprites(16, 16, &vec![0; 16 * 16 * 4], &s).expect("slice");
        assert_eq!(out.len(), 1);
        let mesh = out[0].mesh.as_ref().expect("polygon mesh");
        assert_eq!(mesh.vertices.len(), 6);
        // Six vertices triangulate to 4 triangles = 12 indices.
        assert_eq!(mesh.indices.len(), 12);
    }

    #[test]
    fn automatic_mode_finds_isolated_regions() {
        // 8x4 RGBA, two opaque islands separated by transparent middle column.
        let w = 8u32;
        let h = 4u32;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        // Fill left two columns opaque.
        for y in 0..h {
            for x in 0..2 {
                let i = ((y * w + x) * 4) as usize;
                rgba[i + 3] = 255;
            }
        }
        // Fill right two columns opaque.
        for y in 0..h {
            for x in 6..8 {
                let i = ((y * w + x) * 4) as usize;
                rgba[i + 3] = 255;
            }
        }
        let s = settings_from(
            r#"
[sprite]
mode = "automatic"
[sprite.automatic]
min_alpha = 1
trim = true
"#,
        );
        let out = slice_sprites(w, h, &rgba, &s).expect("slice");
        assert_eq!(out.len(), 2);
        // First region covers left 2 columns x 4 rows.
        assert_eq!(out[0].rect, Rect2::new(Vec2::ZERO, Vec2::new(2.0, 4.0)));
        // Second region covers right two columns.
        assert_eq!(
            out[1].rect,
            Rect2::new(Vec2::new(6.0, 0.0), Vec2::new(8.0, 4.0))
        );
    }

    #[test]
    fn grid_mode_with_offset_and_padding() {
        let s = settings_from(
            r#"
[sprite]
mode = "grid"
[sprite.grid]
cell_size = [4, 4]
offset = [1, 1]
padding = 1
"#,
        );
        // Image 11x6: should fit two cells horizontally (start 1, cell 4 -> ends 5;
        // pad 1 -> next start 6, cell 4 -> ends 10), and one row (start 1, end 5).
        let out = slice_sprites(11, 6, &vec![0; 11 * 6 * 4], &s).expect("slice");
        assert_eq!(out.len(), 2);
        assert_eq!(
            out[0].rect,
            Rect2::new(Vec2::new(1.0, 1.0), Vec2::new(5.0, 5.0))
        );
        assert_eq!(
            out[1].rect,
            Rect2::new(Vec2::new(6.0, 1.0), Vec2::new(10.0, 5.0))
        );
    }
}

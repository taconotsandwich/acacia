//! Seamless multi-tile brush evaluation for height, smooth, flatten, paint,
//! and hole edits.

use std::collections::{BTreeMap, BTreeSet};

use acacia_core::{AssetId, HeightmapFormat};
use acacia_terrain::authoring::{
    BrushFalloff, BrushShape, CHANNELS_PER_SPLATMAP, PaintTool, TerrainBrush, apply_weight_gain,
};
use acacia_terrain::engine::terrain3d::{
    terrain_data_height_range, terrain_data_heightmap_format, terrain_data_heightmap_resolution,
    terrain_data_splatmap_resolution, terrain_data_tile_world_size, terrain_tile_data_heightmap,
    terrain_tile_data_heightmap_mut, terrain_tile_data_hole_mask_mut, terrain_tile_data_splatmaps_mut,
};
use acacia_terrain::{TerrainData, TexelRect, sample_height_nearest, write_heights_region};
use glam::Vec2;

use super::frame::TerrainBrushFrame;
use super::{BrushCommand, BrushError, BrushOperation, LoadedTile};

#[derive(Default)]
pub(super) struct EdgeTouches {
    pub(super) left_inner: bool,
    pub(super) right_inner: bool,
    pub(super) down_inner: bool,
    pub(super) up_inner: bool,
}

impl EdgeTouches {
    fn record(&mut self, x: u32, y: u32, resolution: u32) {
        let last = resolution - 1;
        if x <= 1 {
            self.left_inner = true;
        }
        if x + 1 >= last {
            self.right_inner = true;
        }
        if y <= 1 {
            self.down_inner = true;
        }
        if y + 1 >= last {
            self.up_inner = true;
        }
    }
}

pub(super) fn apply_operation_to_loaded(
    loaded: &mut BTreeMap<[u32; 2], LoadedTile>,
    touched_coords: &BTreeSet<[u32; 2]>,
    terrain_data: &TerrainData,
    frame: &TerrainBrushFrame,
    command: &BrushCommand,
    edge_bands: &mut BTreeMap<[u32; 2], EdgeTouches>,
) -> Result<(), BrushError> {
    let resolution = terrain_data_heightmap_resolution(terrain_data);
    let tile_world_size = terrain_data_tile_world_size(terrain_data);
    let format = terrain_data_heightmap_format(terrain_data);
    let height_range = terrain_data_height_range(terrain_data);
    let step = resolution - 1;
    let spacing = tile_world_size / step as f32;

    match command.operation {
        BrushOperation::SetHeight { height } => {
            let local_target = frame
                .local_height(command.position, height)?
                .clamp(height_range.0, height_range.1);
            let brush = make_brush(command.radius, BrushFalloff::Constant, 1.0);
            for &coord in touched_coords {
                let Some(rect) = tile_brush_rect(coord, resolution, tile_world_size, frame) else {
                    continue;
                };
                let tile = loaded.get_mut(&coord).expect("touched tile loaded");
                let touches = edge_bands.entry(coord).or_default();
                let hm = terrain_tile_data_heightmap_mut(&mut tile.data);
                for y in rect.y..rect.y_end() {
                    let gz = coord[1] * step + y;
                    for x in rect.x..rect.x_end() {
                        let gx = coord[0] * step + x;
                        let intensity = vertex_intensity(&brush, frame, gx, gz, spacing);
                        if intensity <= 0.0 {
                            continue;
                        }
                        write_heights_region(
                            hm,
                            format,
                            resolution,
                            height_range,
                            TexelRect::single(x, y),
                            &[local_target],
                        );
                        touches.record(x, y, resolution);
                    }
                }
            }
        }
        BrushOperation::AddHeight { delta, falloff } => {
            let local_delta = frame.local_delta(delta)?;
            let brush = make_brush(command.radius, falloff_curve(falloff), 1.0);
            for &coord in touched_coords {
                let Some(rect) = tile_brush_rect(coord, resolution, tile_world_size, frame) else {
                    continue;
                };
                let tile = loaded.get_mut(&coord).expect("touched tile loaded");
                let touches = edge_bands.entry(coord).or_default();
                let hm = terrain_tile_data_heightmap_mut(&mut tile.data);
                for y in rect.y..rect.y_end() {
                    let gz = coord[1] * step + y;
                    for x in rect.x..rect.x_end() {
                        let gx = coord[0] * step + x;
                        let intensity = vertex_intensity(&brush, frame, gx, gz, spacing);
                        if intensity <= 0.0 {
                            continue;
                        }
                        let current = sample_height_nearest(hm, format, resolution, height_range, x, y);
                        let next = current + local_delta * intensity;
                        write_heights_region(hm, format, resolution, height_range, TexelRect::single(x, y), &[next]);
                        touches.record(x, y, resolution);
                    }
                }
            }
        }
        BrushOperation::Flatten {
            target_height,
            strength,
            falloff,
        } => {
            let local_target = frame
                .local_height(command.position, target_height)?
                .clamp(height_range.0, height_range.1);
            let brush = make_brush(command.radius, falloff_curve(falloff), strength);
            let blend = strength.clamp(0.0, 1.0);
            if blend > 0.0 {
                for &coord in touched_coords {
                    let Some(rect) = tile_brush_rect(coord, resolution, tile_world_size, frame) else {
                        continue;
                    };
                    let tile = loaded.get_mut(&coord).expect("touched tile loaded");
                    let touches = edge_bands.entry(coord).or_default();
                    let hm = terrain_tile_data_heightmap_mut(&mut tile.data);
                    for y in rect.y..rect.y_end() {
                        let gz = coord[1] * step + y;
                        for x in rect.x..rect.x_end() {
                            let gx = coord[0] * step + x;
                            let intensity = vertex_intensity(&brush, frame, gx, gz, spacing);
                            if intensity <= 0.0 {
                                continue;
                            }
                            let current = sample_height_nearest(hm, format, resolution, height_range, x, y);
                            let next = current + (local_target - current) * blend * intensity;
                            write_heights_region(
                                hm,
                                format,
                                resolution,
                                height_range,
                                TexelRect::single(x, y),
                                &[next],
                            );
                            touches.record(x, y, resolution);
                        }
                    }
                }
            }
        }
        BrushOperation::Smooth { strength, falloff } => {
            let brush = make_brush(command.radius, falloff_curve(falloff), strength);
            let blend = strength.clamp(0.0, 1.0);
            if blend > 0.0 {
                let snapshot: BTreeMap<[u32; 2], Vec<u8>> = loaded
                    .iter()
                    .map(|(&coord, tile)| (coord, terrain_tile_data_heightmap(&tile.data).to_vec()))
                    .collect();
                for &coord in touched_coords {
                    let Some(rect) = tile_brush_rect(coord, resolution, tile_world_size, frame) else {
                        continue;
                    };
                    let tile = loaded.get_mut(&coord).expect("touched tile loaded");
                    let touches = edge_bands.entry(coord).or_default();
                    let hm = terrain_tile_data_heightmap_mut(&mut tile.data);
                    for y in rect.y..rect.y_end() {
                        let gz = (coord[1] * step + y) as i64;
                        for x in rect.x..rect.x_end() {
                            let gx = (coord[0] * step + x) as i64;
                            let intensity = vertex_intensity(&brush, frame, gx as u32, gz as u32, spacing);
                            if intensity <= 0.0 {
                                continue;
                            }
                            let mut sum = 0.0f32;
                            let mut count = 0u32;
                            for dz in -1i64..=1 {
                                for dx in -1i64..=1 {
                                    if let Some(h) = sample_global_height(
                                        &snapshot,
                                        format,
                                        resolution,
                                        height_range,
                                        gx + dx,
                                        gz + dz,
                                    ) {
                                        sum += h;
                                        count += 1;
                                    }
                                }
                            }
                            if count == 0 {
                                continue;
                            }
                            let average = sum / count as f32;
                            let current = sample_global_height(&snapshot, format, resolution, height_range, gx, gz)
                                .expect("center vertex exists in snapshot");
                            let next = current + (average - current) * blend * intensity;
                            write_heights_region(
                                hm,
                                format,
                                resolution,
                                height_range,
                                TexelRect::single(x, y),
                                &[next],
                            );
                            touches.record(x, y, resolution);
                        }
                    }
                }
            }
        }
        BrushOperation::Paint {
            layer_index,
            strength,
            falloff,
        } => {
            apply_paint_to_loaded(
                loaded,
                touched_coords,
                terrain_data,
                frame,
                command.radius,
                layer_index,
                strength,
                falloff,
            );
        }
        BrushOperation::SetHole { is_hole } => {
            let brush = make_brush(command.radius, BrushFalloff::Constant, 1.0);
            for &coord in touched_coords {
                let Some(rect) = tile_brush_rect(coord, resolution, tile_world_size, frame) else {
                    continue;
                };
                let tile = loaded.get_mut(&coord).expect("touched tile loaded");
                let mask = terrain_tile_data_hole_mask_mut(&mut tile.data);
                for y in rect.y..rect.y_end() {
                    let gz = coord[1] * step + y;
                    for x in rect.x..rect.x_end() {
                        let gx = coord[0] * step + x;
                        let intensity = vertex_intensity(&brush, frame, gx, gz, spacing);
                        if intensity <= 0.0 {
                            continue;
                        }
                        let _ = mask.set_hole(x, y, is_hole);
                    }
                }
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn apply_paint_to_loaded(
    loaded: &mut BTreeMap<[u32; 2], LoadedTile>,
    touched_coords: &BTreeSet<[u32; 2]>,
    terrain_data: &TerrainData,
    frame: &TerrainBrushFrame,
    radius: f32,
    layer_index: usize,
    strength: f32,
    falloff: f32,
) {
    let max_gain = strength.clamp(0.0, 1.0);
    if max_gain == 0.0 {
        return;
    }
    let tile_world_size = terrain_data_tile_world_size(terrain_data);
    let brush = make_brush(radius, falloff_curve(falloff), strength);
    let (splatmap_index, channel) = PaintTool::new(layer_index as u8).splatmap_channel();
    let splat_res = terrain_data_splatmap_resolution(terrain_data);
    let splat_step = splat_res.saturating_sub(1).max(1);
    let splat_spacing = tile_world_size / splat_step as f32;
    let pixel_count = (splat_res as usize) * (splat_res as usize);

    for &coord in touched_coords {
        let Some(rect) = tile_brush_rect(coord, splat_res, tile_world_size, frame) else {
            continue;
        };
        let tile = loaded.get_mut(&coord).expect("touched tile loaded");
        let splatmaps = terrain_tile_data_splatmaps_mut(&mut tile.data);
        while splatmaps.len() <= splatmap_index {
            let mut chunk = vec![0u8; pixel_count * CHANNELS_PER_SPLATMAP];
            if splatmaps.is_empty() {
                for pixel in chunk.as_chunks_mut::<CHANNELS_PER_SPLATMAP>().0 {
                    pixel[0] = u8::MAX;
                }
            }
            splatmaps.push(chunk);
        }
        let bytes = &mut splatmaps[splatmap_index];
        for y in rect.y..rect.y_end() {
            let gz = coord[1] * splat_step + y;
            for x in rect.x..rect.x_end() {
                let gx = coord[0] * splat_step + x;
                let intensity = vertex_intensity(&brush, frame, gx, gz, splat_spacing);
                if intensity <= 0.0 {
                    continue;
                }
                let gain = (max_gain * intensity * 255.0).floor() as i32;
                if gain <= 0 {
                    continue;
                }
                let offset = (y as usize * splat_res as usize + x as usize) * CHANNELS_PER_SPLATMAP;
                if offset + CHANNELS_PER_SPLATMAP <= bytes.len() {
                    apply_weight_gain(&mut bytes[offset..offset + CHANNELS_PER_SPLATMAP], channel, gain);
                }
            }
        }
    }
}

fn sample_global_height(
    snapshot: &BTreeMap<[u32; 2], Vec<u8>>,
    format: HeightmapFormat,
    resolution: u32,
    height_range: (f32, f32),
    gx: i64,
    gz: i64,
) -> Option<f32> {
    if gx < 0 || gz < 0 {
        return None;
    }
    let step = (resolution - 1) as i64;
    let tx = (gx / step) as u32;
    let lx = (gx % step) as u32;
    let ty = (gz / step) as u32;
    let ly = (gz % step) as u32;

    let x_candidates: [(u32, u32); 2] = if lx == 0 && tx > 0 {
        [(tx, 0), (tx - 1, resolution - 1)]
    } else {
        [(tx, lx), (tx, lx)]
    };
    let y_candidates: [(u32, u32); 2] = if ly == 0 && ty > 0 {
        [(ty, 0), (ty - 1, resolution - 1)]
    } else {
        [(ty, ly), (ty, ly)]
    };

    for (cx, sx) in x_candidates {
        for (cy, sy) in y_candidates {
            if let Some(bytes) = snapshot.get(&[cx, cy]) {
                return Some(sample_height_nearest(bytes, format, resolution, height_range, sx, sy));
            }
        }
    }
    None
}

fn falloff_curve(falloff: f32) -> BrushFalloff {
    if falloff == 0.0 {
        BrushFalloff::Constant
    } else if (falloff - 1.0).abs() < f32::EPSILON {
        BrushFalloff::Linear
    } else {
        BrushFalloff::Smooth
    }
}

fn make_brush(radius: f32, falloff: BrushFalloff, strength: f32) -> TerrainBrush {
    TerrainBrush {
        radius,
        falloff,
        strength: strength.clamp(0.0, 1.0),
        shape: BrushShape::Circle,
    }
}

fn vertex_intensity(brush: &TerrainBrush, frame: &TerrainBrushFrame, gx: u32, gz: u32, spacing: f32) -> f32 {
    let dist = frame.world_distance(gx as f32 * spacing, gz as f32 * spacing);
    brush.intensity_at(Vec2::new(dist, 0.0))
}

pub(super) fn find_touched_tiles(
    listed_tiles: &BTreeMap<[u32; 2], AssetId>,
    resolution: u32,
    tile_world_size: f32,
    frame: &TerrainBrushFrame,
    world_radius: f32,
) -> BTreeSet<[u32; 2]> {
    let mut touched = BTreeSet::new();
    let step = resolution.saturating_sub(1).max(1);
    let spacing = tile_world_size / step as f32;
    for &coord in listed_tiles.keys() {
        let Some(rect) = tile_brush_rect(coord, resolution, tile_world_size, frame) else {
            continue;
        };
        'tile: for y in rect.y..rect.y_end() {
            let gz = coord[1] * step + y;
            for x in rect.x..rect.x_end() {
                let gx = coord[0] * step + x;
                if frame.world_distance(gx as f32 * spacing, gz as f32 * spacing) < world_radius {
                    touched.insert(coord);
                    break 'tile;
                }
            }
        }
    }
    touched
}

fn tile_brush_rect(
    coord: [u32; 2],
    resolution: u32,
    tile_world_size: f32,
    frame: &TerrainBrushFrame,
) -> Option<TexelRect> {
    if resolution < 2 || tile_world_size <= 0.0 {
        return None;
    }
    let tile_min_x = coord[0] as f32 * tile_world_size;
    let tile_min_z = coord[1] as f32 * tile_world_size;
    let tile_max_x = tile_min_x + tile_world_size;
    let tile_max_z = tile_min_z + tile_world_size;

    let min_x = frame.center_local_xz.x - frame.max_local_dx;
    let max_x = frame.center_local_xz.x + frame.max_local_dx;
    let min_z = frame.center_local_xz.y - frame.max_local_dz;
    let max_z = frame.center_local_xz.y + frame.max_local_dz;
    if max_x < tile_min_x || min_x > tile_max_x || max_z < tile_min_z || min_z > tile_max_z {
        return None;
    }

    let spacing = tile_world_size / (resolution - 1) as f32;
    let x0 = ((min_x - tile_min_x) / spacing).floor().max(0.0) as u32;
    let y0 = ((min_z - tile_min_z) / spacing).floor().max(0.0) as u32;
    let x1 = (((max_x - tile_min_x) / spacing).ceil() as i64 + 1)
        .max(0)
        .min(resolution as i64) as u32;
    let y1 = (((max_z - tile_min_z) / spacing).ceil() as i64 + 1)
        .max(0)
        .min(resolution as i64) as u32;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some(TexelRect::new(x0, y0, x1 - x0, y1 - y0))
}

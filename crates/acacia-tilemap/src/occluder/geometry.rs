use acacia_core::engine::ToGlam;
use acacia_light2d::shadow_pass::MAX_SHADOW_EDGES_2D;
use glam::{IVec2, UVec2, Vec2};

use crate::tile_geometry::{merges_runs, run_points, shape_points};
use crate::tile_merge::{build_solid_mask_where, greedy_merge_solids};
use crate::tilemap::{Tilemap2D, TilemapCollisionChunk};
use crate::tileset::{TileCollision2D, TileDef2D, TileOccluder2D, Tileset2D};

/// Warn when a single 64x64 chunk alone emits more than a quarter of the
/// global per-frame 2D shadow edge budget.
pub(crate) const CHUNK_EDGE_WARNING_THRESHOLD: usize = MAX_SHADOW_EDGES_2D / 4;

pub(super) struct GeneratedOccluder {
    pub chunk: TilemapCollisionChunk,
    pub position: Vec2,
    pub vertices: Vec<Vec2>,
}

fn is_full_solid_occluder(def: &TileDef2D) -> bool {
    matches!(def.occluder, Some(TileOccluder2D::SameAsCollision))
        && matches!(def.collision, Some(TileCollision2D::Full))
}

pub(super) fn generate_occluders(
    tilemap: &Tilemap2D,
    tileset: &Tileset2D,
    ppu: f32,
    chunks: &[TilemapCollisionChunk],
) -> Vec<GeneratedOccluder> {
    if tileset.tiles.iter().all(|def| def.occluder.is_none()) {
        return Vec::new();
    }
    let map_size = tilemap.cell_bounds().size().to_glam().as_uvec2();
    let min = tilemap.cell_bounds().min();
    let tile_size = tileset.tile_size().to_glam().as_vec2();
    let layout = tilemap.grid(tileset.tile_size, ppu);
    let bounds_offset = layout.offset(min.to_glam());
    let mut generated = Vec::new();

    for &chunk in chunks {
        let Some((origin, chunk_size)) = chunk.region(map_size) else {
            continue;
        };
        let mut chunk_edges = 0usize;

        let solid_mask = build_solid_mask_where(
            tilemap.tiles(),
            tileset,
            map_size,
            origin,
            chunk_size,
            is_full_solid_occluder,
        );
        if merges_runs(&layout) {
            for rect in greedy_merge_solids(&solid_mask, chunk_size) {
                let points = run_points(
                    &layout,
                    Vec2::new((origin.x + rect.x) as f32, (origin.y + rect.y) as f32),
                    Vec2::new(rect.w as f32, rect.h as f32),
                );
                let center = (points[0] + points[2]) * 0.5;
                let vertices: Vec<Vec2> = points.into_iter().map(|point| point - center).collect();
                chunk_edges += vertices.len();
                generated.push(GeneratedOccluder {
                    chunk,
                    position: center + bounds_offset,
                    vertices,
                });
            }
        } else {
            for (index, _) in solid_mask.iter().enumerate().filter(|&(_, &solid)| solid) {
                let local = origin + UVec2::new(index as u32 % chunk_size.x, index as u32 / chunk_size.x);
                let cell = min.to_glam() + local.as_ivec2();
                let position = layout.center(cell);
                let vertices: Vec<Vec2> = layout.outline(cell).into_iter().map(|point| point - position).collect();
                chunk_edges += vertices.len();
                generated.push(GeneratedOccluder {
                    chunk,
                    position,
                    vertices,
                });
            }
        }

        for y in origin.y..origin.y + chunk_size.y {
            for x in origin.x..origin.x + chunk_size.x {
                let index = (y as usize) * map_size.x as usize + x as usize;
                let Some(cell) = tilemap.tiles().get(index).copied() else {
                    continue;
                };
                let Some(tile_id) = cell.tile_id() else {
                    continue;
                };
                let Some(def) = tileset.tiles.get(tile_id as usize) else {
                    continue;
                };
                let position = layout.corner(min.to_glam() + IVec2::new(x as i32, y as i32));
                match (&def.occluder, &def.collision) {
                    (Some(TileOccluder2D::SameAsCollision), Some(TileCollision2D::Shape(points))) => {
                        push_custom_polygon(
                            &mut generated,
                            &mut chunk_edges,
                            chunk,
                            position,
                            cell,
                            points,
                            tile_size,
                            ppu,
                        );
                    }
                    (Some(TileOccluder2D::Polygons(polygons)), _) => {
                        for points in polygons {
                            push_custom_polygon(
                                &mut generated,
                                &mut chunk_edges,
                                chunk,
                                position,
                                cell,
                                points,
                                tile_size,
                                ppu,
                            );
                        }
                    }
                    _ => {}
                }
            }
        }

        if chunk_edges > CHUNK_EDGE_WARNING_THRESHOLD {
            tracing::warn!(
                chunk_x = chunk.x,
                chunk_y = chunk.y,
                edges = chunk_edges,
                threshold = CHUNK_EDGE_WARNING_THRESHOLD,
                budget = MAX_SHADOW_EDGES_2D,
                "tilemap2d: occluder chunk ({}, {}) emitted {chunk_edges} shadow edges \
                 (exceeds chunk share {CHUNK_EDGE_WARNING_THRESHOLD} of {MAX_SHADOW_EDGES_2D} budget)",
                chunk.x,
                chunk.y,
            );
        }
    }

    generated
}

#[allow(clippy::too_many_arguments)]
fn push_custom_polygon(
    out: &mut Vec<GeneratedOccluder>,
    chunk_edges: &mut usize,
    chunk: TilemapCollisionChunk,
    position: Vec2,
    cell: crate::TileCell2D,
    points: &[Vec2],
    tile_size: Vec2,
    ppu: f32,
) {
    if points.len() < 3 {
        return;
    }
    let vertices = shape_points(cell, points, tile_size, ppu);
    if !vertices.iter().all(|v| v.is_finite()) {
        return;
    }
    *chunk_edges += vertices.len();
    out.push(GeneratedOccluder {
        chunk,
        position,
        vertices,
    });
}

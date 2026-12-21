use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::{Active, Component, IncludeInactive, With, World};
use acacia_navigation2d::{NavMeshSource, SourceOutline};
use acacia_render2d::{DEFAULT_PIXELS_PER_UNIT, PixelsPerUnit};
use glam::{UVec2, Vec2};

use crate::tile_geometry::{rectangle_points, shape_origin, shape_points};
use crate::tile_merge::{build_solid_mask, greedy_merge_solids};
use crate::{TileCollision2D, TileNavigationShape2D, Tilemap2D, Tileset2D};

/// What a tilemap's navigation source was built from. A clone leaves it off,
/// so the copy builds its own.
#[derive(Component)]
#[component(clone = skip)]
struct NavigationSourceState {
    revision: u64,
    tileset: Arc<Tileset2D>,
    ppu_bits: u32,
}

pub(crate) fn register_components(world: &mut World) {
    world.register_component::<NavMeshSource>("NavMeshSource");
    world.register_component::<NavigationSourceState>("TilemapNavigationSourceState");
}

pub fn tilemap_navigation_sources_system(world: &mut World) {
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map_or(DEFAULT_PIXELS_PER_UNIT, |ppu| ppu.0);
    let mut entities = Vec::new();
    world.query_each::<Entity, IncludeInactive, With<Tilemap2D>>(|(_, entity)| entities.push(entity));
    world.query_each::<Entity, IncludeInactive, With<NavigationSourceState>>(|(_, entity)| entities.push(entity));
    entities.sort_unstable();
    entities.dedup();
    for entity in entities {
        update_source(world, entity, ppu);
    }
}

fn update_source(world: &mut World, entity: Entity, ppu: f32) {
    let Some(query) = world.query_one::<&Tilemap2D, Active, ()>(entity) else {
        clear_source(world, entity);
        return;
    };
    let map = query.get();
    let tileset = map.tileset().get();
    let Some(tileset) = tileset.filter(|tileset| ppu.is_finite() && ppu > 0.0 && tileset.tile_size().min_element() > 0)
    else {
        drop(query);
        clear_source(world, entity);
        return;
    };
    if world
        .get_component::<NavigationSourceState>(entity)
        .is_some_and(|state| {
            state.revision == map.content_revision()
                && Arc::ptr_eq(&state.tileset, &tileset)
                && state.ppu_bits == ppu.to_bits()
        })
        && world.get_component::<NavMeshSource>(entity).is_some()
    {
        return;
    }
    let state = NavigationSourceState {
        revision: map.content_revision(),
        tileset: tileset.clone(),
        ppu_bits: ppu.to_bits(),
    };
    let source = generate_source(map, &tileset, ppu);
    drop(query);
    world.add_component(entity, source);
    world.add_component(entity, state);
}

fn clear_source(world: &mut World, entity: Entity) {
    if world.get_component::<NavigationSourceState>(entity).is_some() {
        world.remove_component::<NavMeshSource>(entity);
        world.remove_component::<NavigationSourceState>(entity);
    }
}

fn generate_source(map: &Tilemap2D, tileset: &Tileset2D, ppu: f32) -> NavMeshSource {
    let mut source = NavMeshSource::default();
    if map.is_empty() {
        return source;
    }
    let size = map.cell_bounds().size().as_uvec2();
    let offset = map.cell_bounds().min().as_vec2();
    let tile_size = tileset.tile_size().as_vec2();
    let world_size = tile_size / ppu;
    let projection = map.projection();
    let mut full_masks = BTreeMap::<u8, Vec<bool>>::new();
    for (index, &cell) in map.tiles().iter().enumerate() {
        let Some(def) = cell.tile_id().and_then(|id| tileset.tiles.get(id as usize)) else {
            continue;
        };
        let grid = Vec2::new((index % size.x as usize) as f32, (index / size.x as usize) as f32) + offset;
        let origin = shape_origin(projection, grid, world_size);
        if let Some(navigation) = &def.navigation {
            match &navigation.shape {
                TileNavigationShape2D::Full => {
                    full_masks
                        .entry(navigation.area)
                        .or_insert_with(|| vec![false; map.tiles().len()])[index] = true;
                }
                TileNavigationShape2D::Polygons(polygons) => {
                    for points in polygons {
                        source.outlines.push(SourceOutline {
                            points: shape_points(cell, points, tile_size, ppu)
                                .into_iter()
                                .map(|point| point + origin)
                                .collect(),
                            area: navigation.area,
                        });
                    }
                }
            }
        }
        if let Some(TileCollision2D::Shape(points)) = &def.collision {
            source.obstructions.push(
                shape_points(cell, points, tile_size, ppu)
                    .into_iter()
                    .map(|point| point + origin)
                    .collect(),
            );
        }
    }
    for (area, mask) in full_masks {
        for rect in greedy_merge_solids(&mask, size) {
            source.outlines.push(SourceOutline {
                points: rectangle_points(
                    projection,
                    Vec2::new(rect.x as f32, rect.y as f32) + offset,
                    Vec2::new(rect.w as f32, rect.h as f32),
                    world_size,
                ),
                area,
            });
        }
    }
    let solid = build_solid_mask(map.tiles(), tileset, size, UVec2::ZERO, size);
    for rect in greedy_merge_solids(&solid, size) {
        source.obstructions.push(rectangle_points(
            projection,
            Vec2::new(rect.x as f32, rect.y as f32) + offset,
            Vec2::new(rect.w as f32, rect.h as f32),
            world_size,
        ));
    }
    source
}

#[cfg(test)]
#[path = "tests/navigation.rs"]
mod tests;

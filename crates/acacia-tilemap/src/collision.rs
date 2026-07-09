//! Tilemap → physics collider generation.
//!
//! Per spec the design notes lines 383–392: when a [`Tilemap`] with collision data
//! is added or modified, generate merged `acacia_physics2d::Collider2D` shapes
//! attached to the tilemap entity as child entities. Two passes:
//!
//! 1. **Greedy merge of `TileCollision::Full` cells** into rectangles, emitted
//!    as `Collider2D::Box` children. The merge is "expand right, then expand
//!    down": for an all-solid rectangular region it produces exactly one box
//!    (satisfies the phase gate at spec line 838), and by construction the
//!    output rectangles are pairwise disjoint.
//! 2. **Per-tile custom shapes** (`TileCollision::Shape(points)`) are never
//!    merged — each becomes its own `Collider2D::Polygon` child (spec line
//!    392).
//!
//! ## Opt-in
//!
//! Generation only runs for tilemap entities that already carry a
//! [`Rigidbody2D`] — most often `BodyType::Static`. Without a body the system
//! is a no-op; the user opts in by attaching one. This avoids surprise physics
//! behaviour and matches the pattern physics2d's `ChildColliderQuery2D` uses
//! to resolve children onto a parent body.
//!
//! ## Coordinate convention
//!
//! For **orthogonal** layers the tilemap entity's `GlobalTransform2D.position`
//! is the **world position of cell `(0, 0)`'s min corner** (matches
//! `frame_prep` and `visible_tile_range`). A child collider's
//! `LocalTransform2D.position` is therefore the cell-min-relative offset to
//! the child's chosen anchor:
//!
//! - `Collider2D::Box` is centred on the child entity, so the child sits at
//!   the merged rect's *centre* in tilemap-local world units.
//! - `Collider2D::Polygon` vertices are interpreted relative to the child
//!   entity, so the child sits at the tile's *min corner* and the polygon
//!   vertices are the original tile-local pixel coords divided by the
//!   project's `PixelsPerUnit`.
//!
//! For **isometric** layers the origin is the world position of cell
//! `(0, 0)`'s *centre* and cell `(gx, gy)` occupies the diamond centred at
//! `((gx - gy) * tw / 2, -(gx + gy) * th / 2)` — rows grow toward the viewer
//! (down-screen in a +Y-up world), the image of the centred unit grid square
//! under the iso linear map (matches `frame_prep`'s quad placement). Merged
//! `Full` rectangles therefore map to **parallelogram polygons** (the linear
//! image of the merged grid rect; cell diamonds tile the plane, so the union
//! is exact), and `Shape` children sit at the cell diamond's bounding-box min
//! corner so the tile-local pixel-coordinate convention carries over
//! unchanged.
//!
//! ## Idempotence
//!
//! The system hashes `(tiles, tileset id, tile_size, pixels_per_unit)` and
//! stores the hash on the tilemap entity as [`TilemapColliderState`]. On
//! subsequent ticks the system skips entities whose stored hash still matches.
//! On a mismatch it despawns the prior generated children (identified by the
//! [`TilemapColliderChild`] marker) before regenerating.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::transform2d::LocalTransform2D;
use acacia_ecs::world::World;
use acacia_ecs::Component;
use acacia_physics2d::{Collider2D, Rigidbody2D};
use acacia_render2d::camera2d::PixelsPerUnit;
use glam::{UVec2, Vec2};

use crate::tilemap::{iso_grid_to_local, Projection, Tilemap};
use crate::tileset::{TileCollision, Tileset};

/// Per-tilemap-entity marker recording the hash of the inputs that produced
/// the current set of generated children. A missing component or hash
/// mismatch triggers regeneration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component)]
pub struct TilemapColliderState {
    pub tiles_hash: u64,
}

/// Marker attached to every child entity spawned by
/// [`generate_tilemap_colliders_system`]. Identifies who to despawn when the
/// owning tilemap regenerates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component)]
pub struct TilemapColliderChild {
    pub tilemap: Entity,
}

/// Default pixels-per-unit used when no `PixelsPerUnit` resource is present.
/// Mirrors `acacia_render2d::DEFAULT_PIXELS_PER_UNIT` so headless tests behave
/// the same as the full plugin stack.
const DEFAULT_PPU: f32 = 100.0;

/// `PreRender` exclusive system. Walks every entity carrying both
/// [`Tilemap`] and [`Rigidbody2D`], regenerates the child collider set when
/// the tilemap's hashed inputs have changed since the last run.
///
/// Tilemaps without a `Rigidbody2D` are skipped (opt-in contract). Tilemaps
/// whose tile grid hasn't been hydrated (`Tilemap::is_empty()`) or whose
/// `Tileset` asset isn't loaded yet are also skipped — both unblock once
/// hydration finishes and the asset finishes loading.
pub fn generate_tilemap_colliders_system(world: &mut World) {
    let tilemap_tid = ComponentTypeId::of::<Tilemap>();
    let body_tid = ComponentTypeId::of::<Rigidbody2D>();

    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .copied()
        .map(|p| p.0)
        .unwrap_or(DEFAULT_PPU);

    let mut candidates: Vec<Entity> = Vec::new();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(tilemap_tid) || !table.has_component(body_tid) {
            continue;
        }
        for entity in table.entities() {
            candidates.push(*entity);
        }
    }

    for entity in candidates {
        regenerate_one(world, entity, ppu);
    }
}

fn regenerate_one(world: &mut World, tilemap_entity: Entity, ppu: f32) {
    let (tiles, size, projection, tile_world_size, tileset_arc) = {
        let Some(tilemap) = world.get_component::<Tilemap>(tilemap_entity) else {
            return;
        };
        if tilemap.is_empty() {
            return;
        }
        let Some(tileset_arc) = tilemap.tileset.get() else {
            return;
        };
        let tile_world_size = Vec2::new(
            tileset_arc.tile_size.x as f32 / ppu,
            tileset_arc.tile_size.y as f32 / ppu,
        );
        (
            tilemap.tiles.clone(),
            tilemap.size,
            tilemap.projection,
            tile_world_size,
            tileset_arc,
        )
    };

    let tileset_id = {
        let tilemap = world
            .get_component::<Tilemap>(tilemap_entity)
            .expect("tilemap exists per the candidate scan");
        tilemap.tileset.id()
    };

    let hash = compute_hash(&tiles, tileset_id, tileset_arc.tile_size, projection, ppu);

    if let Some(existing) = world.get_component::<TilemapColliderState>(tilemap_entity) {
        if existing.tiles_hash == hash {
            return;
        }
    }

    despawn_prior_children(world, tilemap_entity);

    let solid_mask = build_solid_mask(&tiles, &tileset_arc, size);
    let merged = greedy_merge_solids(&solid_mask, size);

    for rect in merged {
        let (position, collider) = match projection {
            Projection::Orthogonal => {
                let center = Vec2::new(
                    (rect.x as f32 + rect.w as f32 * 0.5) * tile_world_size.x,
                    (rect.y as f32 + rect.h as f32 * 0.5) * tile_world_size.y,
                );
                let half_extents = Vec2::new(
                    rect.w as f32 * 0.5 * tile_world_size.x,
                    rect.h as f32 * 0.5 * tile_world_size.y,
                );
                (center, Collider2D::Box { half_extents })
            }
            Projection::Isometric => {
                // The merged rect covers cells gx ∈ [x, x+w), gy ∈ [y, y+h);
                // each cell's diamond is the image of its centred unit grid
                // square under the iso map, so the union is the image of the
                // continuous grid rect [x-½, x+w-½] × [y-½, y+h-½] — a
                // parallelogram. The iso map reverses orientation (negative
                // determinant: world y is negated so rows grow toward the
                // viewer), so the corners are emitted in grid-CW order, which
                // the map flips back to the world-CCW order
                // `Collider2D::Polygon` requires.
                let min = Vec2::new(rect.x as f32 - 0.5, rect.y as f32 - 0.5);
                let max = min + Vec2::new(rect.w as f32, rect.h as f32);
                let centre = iso_grid_to_local((min + max) * 0.5, tile_world_size);
                let vertices = [
                    Vec2::new(min.x, min.y),
                    Vec2::new(min.x, max.y),
                    Vec2::new(max.x, max.y),
                    Vec2::new(max.x, min.y),
                ]
                .into_iter()
                .map(|g| iso_grid_to_local(g, tile_world_size) - centre)
                .collect();
                (centre, Collider2D::Polygon { vertices })
            }
        };
        let child = world.spawn();
        world.add_component(child, collider);
        world.add_component(
            child,
            LocalTransform2D {
                position,
                ..Default::default()
            },
        );
        world.add_component(
            child,
            TilemapColliderChild {
                tilemap: tilemap_entity,
            },
        );
        world.set_parent(child, tilemap_entity);
    }

    for ty in 0..size.y {
        for tx in 0..size.x {
            let i = (ty as usize) * (size.x as usize) + tx as usize;
            let Some(tile_id) = tiles[i] else { continue };
            let Some(def) = tileset_arc.tiles.get(tile_id as usize) else {
                continue;
            };
            let Some(TileCollision::Shape(points)) = def.collision.as_ref() else {
                continue;
            };
            let vertices: Vec<Vec2> = points
                .iter()
                .map(|p| Vec2::new(p.x / ppu, p.y / ppu))
                .collect();
            // Shape vertices are tile-local pixel coords against the cell's
            // bounding box; anchor the child at that box's min corner in both
            // projections (for iso, the diamond's bbox min).
            let tile_min_local = match projection {
                Projection::Orthogonal => Vec2::new(tx as f32, ty as f32) * tile_world_size,
                Projection::Isometric => {
                    iso_grid_to_local(Vec2::new(tx as f32, ty as f32), tile_world_size)
                        - tile_world_size * 0.5
                }
            };
            let child = world.spawn();
            world.add_component(child, Collider2D::Polygon { vertices });
            world.add_component(
                child,
                LocalTransform2D {
                    position: tile_min_local,
                    ..Default::default()
                },
            );
            world.add_component(
                child,
                TilemapColliderChild {
                    tilemap: tilemap_entity,
                },
            );
            world.set_parent(child, tilemap_entity);
        }
    }

    world.add_component(tilemap_entity, TilemapColliderState { tiles_hash: hash });
}

fn despawn_prior_children(world: &mut World, tilemap_entity: Entity) {
    let descendants = world.collect_descendants(tilemap_entity);
    let to_despawn: Vec<Entity> = descendants
        .into_iter()
        .filter(|child| {
            world
                .get_component::<TilemapColliderChild>(*child)
                .map(|m| m.tilemap == tilemap_entity)
                .unwrap_or(false)
        })
        .collect();
    for child in to_despawn {
        world.despawn_recursive(child);
    }
}

fn build_solid_mask(tiles: &[Option<u16>], tileset: &Tileset, size: UVec2) -> Vec<bool> {
    let mut mask = vec![false; (size.x as usize).saturating_mul(size.y as usize)];
    for (i, slot) in tiles.iter().enumerate() {
        let Some(id) = *slot else { continue };
        let Some(def) = tileset.tiles.get(id as usize) else {
            continue;
        };
        if matches!(def.collision, Some(TileCollision::Full)) {
            mask[i] = true;
        }
    }
    mask
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TileRect {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

fn greedy_merge_solids(solid: &[bool], size: UVec2) -> Vec<TileRect> {
    if size.x == 0 || size.y == 0 {
        return Vec::new();
    }
    let stride = size.x as usize;
    let mut visited = vec![false; solid.len()];
    let mut out: Vec<TileRect> = Vec::new();

    for y in 0..size.y {
        for x in 0..size.x {
            let idx = (y as usize) * stride + x as usize;
            if visited[idx] || !solid[idx] {
                continue;
            }

            let mut w = 1u32;
            while x + w < size.x {
                let i = (y as usize) * stride + (x + w) as usize;
                if !solid[i] || visited[i] {
                    break;
                }
                w += 1;
            }

            let mut h = 1u32;
            'expand_down: while y + h < size.y {
                let row = y + h;
                for dx in 0..w {
                    let i = (row as usize) * stride + (x + dx) as usize;
                    if !solid[i] || visited[i] {
                        break 'expand_down;
                    }
                }
                h += 1;
            }

            for dy in 0..h {
                for dx in 0..w {
                    visited[((y + dy) as usize) * stride + (x + dx) as usize] = true;
                }
            }
            out.push(TileRect { x, y, w, h });
        }
    }
    out
}

fn compute_hash(
    tiles: &[Option<u16>],
    tileset_id: acacia_core::AssetId,
    tile_size: UVec2,
    projection: Projection,
    ppu: f32,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    tiles.hash(&mut hasher);
    tileset_id.uuid().hash(&mut hasher);
    tile_size.x.hash(&mut hasher);
    tile_size.y.hash(&mut hasher);
    (projection as u32).hash(&mut hasher);
    ppu.to_bits().hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_ecs::hierarchy::{Children, Parent};
    use acacia_ecs::transform2d::GlobalTransform2D;
    use acacia_ecs::World;
    use acacia_loader::Handle;
    use acacia_physics2d::{BodyType, Rigidbody2D};
    use acacia_render2d::{Rect2, TextureAtlas};
    use glam::Vec2;
    use proptest::prelude::*;

    use crate::tileset::{TileDef, Tileset};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<Tilemap>("Tilemap");
        world.register_component::<Rigidbody2D>("Rigidbody2D");
        world.register_component::<Collider2D>("Collider2D");
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world.register_component::<TilemapColliderState>("TilemapColliderState");
        world.register_component::<TilemapColliderChild>("TilemapColliderChild");
        world
    }

    fn loaded_tileset(tile_size: UVec2, defs: Vec<TileDef>) -> (Handle<Tileset>, AssetId) {
        let atlas_id = AssetId::new();
        let atlas_handle = Handle::<TextureAtlas>::new(atlas_id);
        atlas_handle.set_loading();
        atlas_handle.set_loaded(TextureAtlas {
            width: 64,
            height: 64,
            ..Default::default()
        });

        let id = AssetId::new();
        let handle = Handle::<Tileset>::new(id);
        handle.set_loading();
        handle.set_loaded(Tileset {
            atlas: atlas_handle,
            tile_size,
            tiles: defs,
        });
        (handle, id)
    }

    fn def_full() -> TileDef {
        TileDef {
            sprite_rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
            anchor: None,
            collision: Some(TileCollision::Full),
            properties: Default::default(),
        }
    }

    fn def_shape(points: Vec<Vec2>) -> TileDef {
        TileDef {
            sprite_rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
            anchor: None,
            collision: Some(TileCollision::Shape(points)),
            properties: Default::default(),
        }
    }

    fn def_no_collision() -> TileDef {
        TileDef::from_rect(Rect2::new(Vec2::ZERO, Vec2::splat(16.0)))
    }

    fn make_static_body() -> Rigidbody2D {
        Rigidbody2D {
            body_type: BodyType::Static,
            ..Default::default()
        }
    }

    fn spawn_tilemap(
        world: &mut World,
        tiles: Vec<Option<u16>>,
        size: UVec2,
        tileset: Handle<Tileset>,
    ) -> Entity {
        let tilemap = Tilemap::with_tiles(tileset, Handle::new(AssetId::new()), size, 0, 0, tiles)
            .expect("tile-length matches size");
        let e = world.spawn();
        world.add_component(e, tilemap);
        e
    }

    fn collider_children(world: &World, parent: Entity) -> Vec<Entity> {
        world
            .collect_descendants(parent)
            .into_iter()
            .filter(|c| world.get_component::<TilemapColliderChild>(*c).is_some())
            .collect()
    }

    // ---- spec phase-gate 1: 10x10 all-solid → exactly one box --------------

    #[test]
    fn merges_all_solid_10x10_into_one_box() {
        let mut world = setup_world();
        let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
        let e = spawn_tilemap(&mut world, vec![Some(0); 100], UVec2::new(10, 10), tileset);
        world.add_component(e, make_static_body());

        generate_tilemap_colliders_system(&mut world);

        let kids = collider_children(&world, e);
        assert_eq!(kids.len(), 1, "expected exactly one merged box");
        let collider = world
            .get_component::<Collider2D>(kids[0])
            .expect("collider on child");
        match collider {
            Collider2D::Box { half_extents } => {
                // tile_size 16 / ppu 100 = 0.16 per tile; 10 tiles → half = 5 tiles.
                assert!((half_extents.x - 5.0 * 0.16).abs() < 1e-5);
                assert!((half_extents.y - 5.0 * 0.16).abs() < 1e-5);
            }
            other => panic!("expected Box, got {other:?}"),
        }
    }

    // ---- spec phase-gate 2: no overlapping output (proptest) ---------------

    proptest! {
        #[test]
        fn pairwise_non_overlapping_proptest(mask in proptest::collection::vec(any::<bool>(), 64..=64)) {
            let size = UVec2::new(8, 8);
            let rects = greedy_merge_solids(&mask, size);
            for i in 0..rects.len() {
                for j in (i + 1)..rects.len() {
                    let a = rects[i];
                    let b = rects[j];
                    let no_overlap = a.x + a.w <= b.x
                        || b.x + b.w <= a.x
                        || a.y + a.h <= b.y
                        || b.y + b.h <= a.y;
                    prop_assert!(no_overlap, "rects {:?} and {:?} overlap", a, b);
                }
            }
            // Coverage: every solid cell must be inside at least one rect.
            for y in 0..size.y {
                for x in 0..size.x {
                    let idx = (y * size.x + x) as usize;
                    if !mask[idx] { continue; }
                    let covered = rects.iter().any(|r| {
                        x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
                    });
                    prop_assert!(covered, "solid cell ({},{}) not covered", x, y);
                }
            }
        }
    }

    // ---- spec line 392: custom Shape tiles stay individual polygons --------

    #[test]
    fn custom_shapes_emit_individual_polygons() {
        let mut world = setup_world();
        let triangle = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(16.0, 0.0),
            Vec2::new(8.0, 16.0),
        ];
        let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_shape(triangle.clone())]);
        let e = spawn_tilemap(
            &mut world,
            vec![Some(0), Some(0)],
            UVec2::new(2, 1),
            tileset,
        );
        world.add_component(e, make_static_body());

        generate_tilemap_colliders_system(&mut world);

        let kids = collider_children(&world, e);
        assert_eq!(kids.len(), 2, "two polygon children, no merge");
        for child in kids {
            let collider = world.get_component::<Collider2D>(child).unwrap();
            match collider {
                Collider2D::Polygon { vertices } => {
                    assert_eq!(vertices.len(), 3);
                    // Vertices scaled by 1/ppu = 1/100 → first vertex at (0, 0)
                    // remains (0, 0); last at (8/100, 16/100).
                    assert!((vertices[2].x - 0.08).abs() < 1e-5);
                    assert!((vertices[2].y - 0.16).abs() < 1e-5);
                }
                other => panic!("expected Polygon, got {other:?}"),
            }
        }
    }

    // ---- isometric layers: diamonds / parallelograms ------------------------

    fn spawn_iso_tilemap(
        world: &mut World,
        tiles: Vec<Option<u16>>,
        size: UVec2,
        tileset: Handle<Tileset>,
    ) -> Entity {
        let tilemap = Tilemap::with_tiles(tileset, Handle::new(AssetId::new()), size, 0, 0, tiles)
            .expect("tile-length matches size")
            .with_projection(Projection::Isometric);
        let e = world.spawn();
        world.add_component(e, tilemap);
        e
    }

    fn assert_vec2_eq(actual: Vec2, expected: Vec2, context: &str) {
        assert!(
            (actual - expected).abs().max_element() < 1e-5,
            "{context}: got {actual:?}, expected {expected:?}"
        );
    }

    #[test]
    fn iso_full_cell_emits_diamond_polygon_at_cell_centre() {
        let mut world = setup_world();
        // tile_size (16, 8) at default ppu 100 → tile_world_size (0.16, 0.08).
        let (tileset, _) = loaded_tileset(UVec2::new(16, 8), vec![def_full()]);
        let e = spawn_iso_tilemap(&mut world, vec![Some(0)], UVec2::new(1, 1), tileset);
        world.add_component(e, make_static_body());

        generate_tilemap_colliders_system(&mut world);

        let kids = collider_children(&world, e);
        assert_eq!(kids.len(), 1, "one Full cell → one polygon child");
        let pos = world
            .get_component::<LocalTransform2D>(kids[0])
            .unwrap()
            .position;
        assert_vec2_eq(pos, Vec2::ZERO, "cell (0,0) centre is the iso origin");
        match world.get_component::<Collider2D>(kids[0]).unwrap() {
            Collider2D::Polygon { vertices } => {
                assert_eq!(vertices.len(), 4);
                // The cell diamond, CCW: top, left, bottom, right.
                assert_vec2_eq(vertices[0], Vec2::new(0.0, 0.04), "top corner");
                assert_vec2_eq(vertices[1], Vec2::new(-0.08, 0.0), "left corner");
                assert_vec2_eq(vertices[2], Vec2::new(0.0, -0.04), "bottom corner");
                assert_vec2_eq(vertices[3], Vec2::new(0.08, 0.0), "right corner");
            }
            other => panic!("expected Polygon for iso Full cell, got {other:?}"),
        }
    }

    #[test]
    fn iso_merged_block_emits_single_parallelogram() {
        let mut world = setup_world();
        let (tileset, _) = loaded_tileset(UVec2::new(16, 8), vec![def_full()]);
        let e = spawn_iso_tilemap(&mut world, vec![Some(0); 4], UVec2::new(2, 2), tileset);
        world.add_component(e, make_static_body());

        generate_tilemap_colliders_system(&mut world);

        let kids = collider_children(&world, e);
        assert_eq!(
            kids.len(),
            1,
            "2x2 all-solid block must merge to one polygon"
        );
        let pos = world
            .get_component::<LocalTransform2D>(kids[0])
            .unwrap()
            .position;
        // Centroid = iso image of the grid-rect centre (0.5, 0.5).
        assert_vec2_eq(pos, Vec2::new(0.0, -0.04), "merged block centroid");
        match world.get_component::<Collider2D>(kids[0]).unwrap() {
            Collider2D::Polygon { vertices } => {
                assert_eq!(vertices.len(), 4);
                // A 2x2 grid block maps to a double-size diamond.
                assert_vec2_eq(vertices[0], Vec2::new(0.0, 0.08), "grid-min corner");
                assert_vec2_eq(vertices[1], Vec2::new(-0.16, 0.0), "grid +y corner");
                assert_vec2_eq(vertices[2], Vec2::new(0.0, -0.08), "grid-max corner");
                assert_vec2_eq(vertices[3], Vec2::new(0.16, 0.0), "grid +x corner");
            }
            other => panic!("expected Polygon for merged iso block, got {other:?}"),
        }
    }

    #[test]
    fn iso_shape_child_sits_at_diamond_bbox_min() {
        let mut world = setup_world();
        let triangle = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(16.0, 0.0),
            Vec2::new(8.0, 8.0),
        ];
        let (tileset, _) = loaded_tileset(UVec2::new(16, 8), vec![def_shape(triangle)]);
        // 1x2 grid with the shape tile in cell (0, 1).
        let e = spawn_iso_tilemap(&mut world, vec![None, Some(0)], UVec2::new(1, 2), tileset);
        world.add_component(e, make_static_body());

        generate_tilemap_colliders_system(&mut world);

        let kids = collider_children(&world, e);
        assert_eq!(kids.len(), 1);
        let pos = world
            .get_component::<LocalTransform2D>(kids[0])
            .unwrap()
            .position;
        // Cell (0,1) centre = iso (-0.08, -0.04); bbox min = centre - tws/2.
        assert_vec2_eq(pos, Vec2::new(-0.16, -0.08), "diamond bbox min corner");
    }

    #[test]
    fn projection_change_regenerates_colliders() {
        let mut world = setup_world();
        let (tileset, _) = loaded_tileset(UVec2::new(16, 8), vec![def_full()]);
        let e = spawn_tilemap(&mut world, vec![Some(0)], UVec2::new(1, 1), tileset);
        world.add_component(e, make_static_body());

        generate_tilemap_colliders_system(&mut world);
        let kids = collider_children(&world, e);
        assert!(matches!(
            world.get_component::<Collider2D>(kids[0]).unwrap(),
            Collider2D::Box { .. }
        ));

        // Flip the projection in place: the input hash must change so the
        // box child is replaced by the iso diamond.
        let tilemap = world.get_component::<Tilemap>(e).unwrap().clone();
        world.add_component(e, tilemap.with_projection(Projection::Isometric));
        generate_tilemap_colliders_system(&mut world);

        let kids = collider_children(&world, e);
        assert_eq!(kids.len(), 1);
        assert!(
            matches!(
                world.get_component::<Collider2D>(kids[0]).unwrap(),
                Collider2D::Polygon { .. }
            ),
            "projection flip must regenerate the collider set"
        );
    }

    // ---- Box + polygon coexist in one run ----------------------------------

    #[test]
    fn mixed_full_and_shape_emit_correct_mix() {
        let mut world = setup_world();
        let triangle = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(16.0, 0.0),
            Vec2::new(8.0, 16.0),
        ];
        // id 0 = Full, id 1 = Shape(triangle).
        let (tileset, _) =
            loaded_tileset(UVec2::new(16, 16), vec![def_full(), def_shape(triangle)]);
        // 2x2 grid: two Full on the bottom row, two Shape on the top row.
        let tiles = vec![Some(0), Some(0), Some(1), Some(1)];
        let e = spawn_tilemap(&mut world, tiles, UVec2::new(2, 2), tileset);
        world.add_component(e, make_static_body());

        generate_tilemap_colliders_system(&mut world);

        let kids = collider_children(&world, e);
        let mut boxes = 0;
        let mut polys = 0;
        for child in kids {
            match world.get_component::<Collider2D>(child).unwrap() {
                Collider2D::Box { .. } => boxes += 1,
                Collider2D::Polygon { .. } => polys += 1,
                other => panic!("unexpected collider {other:?}"),
            }
        }
        assert_eq!(boxes, 1, "two Full tiles merge into one box");
        assert_eq!(polys, 2, "two Shape tiles stay individual");
    }

    // ---- opt-in: no Rigidbody2D ⇒ no colliders -----------------------------

    #[test]
    fn no_rigidbody_means_no_colliders() {
        let mut world = setup_world();
        let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
        let e = spawn_tilemap(&mut world, vec![Some(0); 4], UVec2::new(2, 2), tileset);
        // No Rigidbody2D added.

        generate_tilemap_colliders_system(&mut world);

        assert!(
            collider_children(&world, e).is_empty(),
            "no body ⇒ no colliders"
        );
        assert!(
            world.get_component::<TilemapColliderState>(e).is_none(),
            "state should not be written when system is a no-op"
        );
    }

    // ---- skip paths --------------------------------------------------------

    #[test]
    fn empty_tilemap_emits_no_children() {
        let mut world = setup_world();
        let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
        // size = (0, 0) ⇒ tilemap.is_empty() == true.
        let tilemap = Tilemap::empty(tileset, Handle::new(AssetId::new()), UVec2::ZERO, 0, 0);
        let e = world.spawn();
        world.add_component(e, tilemap);
        world.add_component(e, make_static_body());

        generate_tilemap_colliders_system(&mut world);

        assert!(collider_children(&world, e).is_empty());
        assert!(world.get_component::<TilemapColliderState>(e).is_none());
    }

    #[test]
    fn unloaded_tileset_skips() {
        let mut world = setup_world();
        // Build a Handle that is NOT loaded (just `new`, no `set_loaded`).
        let tileset_handle = Handle::<Tileset>::new(AssetId::new());
        let e = spawn_tilemap(
            &mut world,
            vec![Some(0); 4],
            UVec2::new(2, 2),
            tileset_handle,
        );
        world.add_component(e, make_static_body());

        generate_tilemap_colliders_system(&mut world);

        assert!(collider_children(&world, e).is_empty());
        assert!(world.get_component::<TilemapColliderState>(e).is_none());
    }

    // ---- regen on tile change ---------------------------------------------

    #[test]
    fn regenerates_when_tiles_change() {
        let mut world = setup_world();
        let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full(), def_no_collision()]);
        let e = spawn_tilemap(&mut world, vec![Some(0); 4], UVec2::new(2, 2), tileset);
        world.add_component(e, make_static_body());

        generate_tilemap_colliders_system(&mut world);
        let first_run = collider_children(&world, e).len();
        assert_eq!(first_run, 1, "2x2 all-solid → one merged box");

        // Make the top-right cell empty (no collision id 1).
        {
            let tilemap = world.get_component_mut::<Tilemap>(e).unwrap();
            tilemap.tiles[1] = Some(1);
        }

        generate_tilemap_colliders_system(&mut world);
        let second_run = collider_children(&world, e);
        // The new mask is `[Full, _, Full, Full]` — three solid cells in an
        // L-shape. Greedy emits the bottom-row 2x1 box first, then a single
        // cell on the top-left, totalling 2 children.
        assert_eq!(
            second_run.len(),
            2,
            "L-shape after edit → exactly two boxes, got {}",
            second_run.len()
        );
    }

    #[test]
    fn idempotent_when_unchanged() {
        let mut world = setup_world();
        let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
        let e = spawn_tilemap(&mut world, vec![Some(0); 4], UVec2::new(2, 2), tileset);
        world.add_component(e, make_static_body());

        generate_tilemap_colliders_system(&mut world);
        let kids_after_first = collider_children(&world, e);
        let snapshot: Vec<Entity> = kids_after_first.clone();

        generate_tilemap_colliders_system(&mut world);
        generate_tilemap_colliders_system(&mut world);

        let kids_now = collider_children(&world, e);
        assert_eq!(
            kids_now, snapshot,
            "rerun must not despawn or respawn children"
        );
    }

    // ---- robustness --------------------------------------------------------

    #[test]
    fn out_of_bounds_tile_id_is_skipped_silently() {
        let mut world = setup_world();
        // Tileset has one entry; tile id 99 will be out of range.
        let (tileset, _) = loaded_tileset(UVec2::new(16, 16), vec![def_full()]);
        let e = spawn_tilemap(
            &mut world,
            vec![Some(99), Some(0), Some(0), Some(0)],
            UVec2::new(2, 2),
            tileset,
        );
        world.add_component(e, make_static_body());

        generate_tilemap_colliders_system(&mut world);

        // Only the three valid Full cells contribute; greedy_merge produces a
        // 2x1 box (bottom row) and a 1x1 box (top-right), total 2.
        let kids = collider_children(&world, e);
        assert_eq!(kids.len(), 2, "OOB id treated as non-solid, no panic");
    }
}

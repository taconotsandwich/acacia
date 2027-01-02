use acacia_core::engine::EntityBits;
use acacia_core::engine::ToScript;
use std::sync::Arc;

use acacia_benchmark_support::{criterion_case, criterion_parameterized_cases};
use acacia_core::{Aabb3D, Entity, Quaternion, Vector3};
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation::{
    agent_type::AgentType,
    rvo::{RvoAgentParams, RvoSimulation},
};
use acacia_navigation3d::bake::{BakeObstacle, BakeSurface, NavMeshBakeSettings3D, rebake_region};
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::obstacle::{ObstacleShape3D, ObstacleVolume};
use acacia_navigation3d::query::NavMeshQuery3D;
use acacia_navigation3d::tiled::{TileCoord, mesh::TiledNavMesh, query::TiledNavMeshQuery};
use acacia_navigation3d::{NavBvh, NavMeshBuilder3D, NavigationWorld3D};
use criterion::{BatchSize, Criterion, criterion_main};
use glam::{Vec2, Vec3};

fn rvo_fixture(count: usize, sample_offset: f32) -> RvoSimulation {
    let mut simulation = RvoSimulation::new();
    let params = RvoAgentParams::default();
    let side = (count as f32).sqrt().ceil() as usize;
    let center = Vec2::splat(side as f32 / 2.0);
    for index in 0..count {
        let position = Vec2::new((index % side) as f32, (index / side) as f32) + Vec2::splat(sample_offset);
        let entity = Entity::new(index as u32, 1);
        simulation.add_agent(entity, params);
        simulation.set_position(entity, position);
        simulation.set_preferred_velocity(entity, (center - position).normalize_or_zero() * params.max_speed);
    }
    simulation
}

fn make_triangle(verts: [u32; 3], neighbors: [u32; 3]) -> NavMeshPolygon3D {
    let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
    vertex_indices[..3].copy_from_slice(&verts);
    let mut polygon_neighbors = [NavMeshPolygon3D::SENTINEL; 6];
    polygon_neighbors[..3].copy_from_slice(&neighbors);
    NavMeshPolygon3D {
        vertex_indices,
        neighbors: polygon_neighbors,
        vertex_count: 3,
        area: AREA_WALKABLE,
    }
}

fn triangle_grid_nav_mesh(width: usize, depth: usize) -> NavMesh3D {
    let columns = width + 1;
    let rows = depth + 1;
    let vertices = (0..rows)
        .flat_map(|row| (0..columns).map(move |column| Vec3::new(column as f32, 0.0, row as f32)))
        .collect::<Vec<_>>();
    let vertex = |column: usize, row: usize| -> u32 { (row * columns + column) as u32 };
    let triangle = |column: usize, row: usize, kind: usize| -> u32 { ((row * width + column) * 2 + kind) as u32 };
    let mut polygons = Vec::with_capacity(width * depth * 2);
    for row in 0..depth {
        for column in 0..width {
            let south = if row > 0 {
                triangle(column, row - 1, 1)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            let west = if column > 0 {
                triangle(column - 1, row, 1)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            polygons.push(make_triangle(
                [vertex(column, row), vertex(column + 1, row), vertex(column, row + 1)],
                [south, triangle(column, row, 1), west],
            ));
            let east = if column + 1 < width {
                triangle(column + 1, row, 0)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            let north = if row + 1 < depth {
                triangle(column, row + 1, 0)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            polygons.push(make_triangle(
                [
                    vertex(column + 1, row),
                    vertex(column + 1, row + 1),
                    vertex(column, row + 1),
                ],
                [east, north, triangle(column, row, 0)],
            ));
        }
    }
    let area_ids = vec![AREA_WALKABLE; polygons.len()];
    let bvh = NavBvh::build(&polygons, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId(0));
    mesh.set_for_test(vertices, polygons, area_ids, bvh);
    mesh
}

fn dense_bake_fixture(sample_offset: f32) -> (NavMeshBuilder3D, AgentType, NavMeshBakeSettings3D) {
    let columns = 72;
    let step = 10.0 / 71.0;
    let vertices = (0..columns)
        .flat_map(|row| {
            (0..columns).map(move |column| {
                Vec3::new(
                    column as f32 * step + sample_offset,
                    0.0,
                    row as f32 * step + sample_offset,
                )
            })
        })
        .collect::<Vec<_>>();
    let mut indices = Vec::with_capacity(71 * 71 * 6);
    for row in 0..71 {
        for column in 0..71 {
            let bottom_left = (row * columns + column) as u32;
            let bottom_right = bottom_left + 1;
            let top_left = bottom_left + columns as u32;
            let top_right = top_left + 1;
            indices.extend_from_slice(&[bottom_left, top_left, bottom_right, bottom_right, top_left, top_right]);
        }
    }
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(BakeSurface {
        vertices: vertices.to_script(),
        indices,
        area_override: None,
    });
    let settings = NavMeshBakeSettings3D {
        cell_size: 0.5,
        cell_height: 0.2,
        ..NavMeshBakeSettings3D::default()
    };
    (builder, AgentType::default(), settings)
}

fn obstacle_bake_fixture(sample_offset: f32) -> (NavMeshBuilder3D, AgentType, NavMeshBakeSettings3D) {
    let mut builder = NavMeshBuilder3D::new();
    let offset = Vec3::new(sample_offset, 0.0, sample_offset);
    builder.add_surface(quad_surface(Vec3::new(-10.0, 0.0, -10.0) + offset, 20.0));
    builder.add_obstacle(BakeObstacle {
        shape: ObstacleShape3D::Box {
            half_extents: Vector3::ONE,
        },
        transform: (offset.to_script(), Quaternion::IDENTITY),
    });
    (builder, AgentType::default(), NavMeshBakeSettings3D::default())
}

fn recarve_fixture(sample_seed: u64) -> (NavigationWorld3D, Vec<ObstacleVolume>) {
    let mut world = NavigationWorld3D::new();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId(0), triangle_grid_nav_mesh(50, 50));
    let mut seed = sample_seed as u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) as f32 / 65_536.0
    };
    let footprints = (0..100)
        .map(|_| {
            let center_x = next() * 48.0 + 1.0;
            let center_z = next() * 48.0 + 1.0;
            ObstacleVolume::unbounded(vec![
                Vec2::new(center_x - 0.5, center_z - 0.5),
                Vec2::new(center_x + 0.5, center_z - 0.5),
                Vec2::new(center_x + 0.5, center_z + 0.5),
                Vec2::new(center_x - 0.5, center_z + 0.5),
            ])
        })
        .collect();
    (world, footprints)
}

fn quad_surface(corner: Vec3, size: f32) -> BakeSurface {
    BakeSurface {
        vertices: vec![
            corner.to_script(),
            (corner + Vec3::X * size).to_script(),
            (corner + (Vec3::X + Vec3::Z) * size).to_script(),
            (corner + Vec3::Z * size).to_script(),
        ],
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    }
}

fn rebake_settings() -> NavMeshBakeSettings3D {
    NavMeshBakeSettings3D {
        cell_size: 1.0,
        cell_height: 0.2,
        min_region_area: 4,
        merge_region_area: 8,
        max_edge_length: 12.0,
        max_simplification_error: 1.3,
        max_verts_per_poly: 6,
        detail_sample_distance: 6.0,
        detail_sample_max_error: 1.0,
        bounds: None,
        two_sided_surfaces: false,
    }
}

struct RebakeFixture {
    builder: NavMeshBuilder3D,
    agent: AgentType,
    settings: NavMeshBakeSettings3D,
    initial: NavMesh3D,
    dirty: Aabb3D,
}

fn rebake_fixture(sample_offset: f32) -> RebakeFixture {
    let mut builder = NavMeshBuilder3D::new();
    let offset = Vec3::new(sample_offset, 0.0, sample_offset);
    builder.add_surface(quad_surface(offset, 200.0));
    let agent = AgentType::default();
    let settings = rebake_settings();
    let initial = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("initial bake");
    let dirty = Aabb3D::from_min_max(
        (Vec3::new(95.0, -1.0, 95.0) + offset).to_script(),
        (Vec3::new(105.0, 1.0, 105.0) + offset).to_script(),
    );
    RebakeFixture {
        builder,
        agent,
        settings,
        initial,
        dirty,
    }
}

fn quad_grid_nav_mesh(width: usize, depth: usize) -> NavMesh3D {
    let columns = width + 1;
    let vertices = (0..=depth)
        .flat_map(|row| (0..=width).map(move |column| Vec3::new(column as f32, 0.0, row as f32)))
        .collect::<Vec<_>>();
    let vertex = |column: usize, row: usize| -> u32 { (row * columns + column) as u32 };
    let polygon = |column: usize, row: usize| -> u32 { (row * width + column) as u32 };
    let mut polygons = Vec::with_capacity(width * depth);
    for row in 0..depth {
        for column in 0..width {
            let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
            vertex_indices[..4].copy_from_slice(&[
                vertex(column, row),
                vertex(column + 1, row),
                vertex(column + 1, row + 1),
                vertex(column, row + 1),
            ]);
            let mut neighbors = [NavMeshPolygon3D::SENTINEL; 6];
            if row > 0 {
                neighbors[0] = polygon(column, row - 1);
            }
            if column + 1 < width {
                neighbors[1] = polygon(column + 1, row);
            }
            if row + 1 < depth {
                neighbors[2] = polygon(column, row + 1);
            }
            if column > 0 {
                neighbors[3] = polygon(column - 1, row);
            }
            polygons.push(NavMeshPolygon3D {
                vertex_indices,
                neighbors,
                vertex_count: 4,
                area: AREA_WALKABLE,
            });
        }
    }
    let area_ids = vec![AREA_WALKABLE; polygons.len()];
    let bvh = NavBvh::build(&polygons, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId(0));
    mesh.set_for_test(vertices, polygons, area_ids, bvh);
    mesh
}

fn tiled_fixture(sample_seed: u64) -> (TiledNavMeshQuery, Vec<(Vec3, Vec3)>) {
    let mesh = quad_grid_nav_mesh(100, 100);
    let tiled = TiledNavMesh::new(10.0, NavAgentTypeId(0));
    for row in 0..10 {
        for column in 0..10 {
            let coordinate = TileCoord::new(column, row);
            tiled.load_tile(
                coordinate,
                acacia_navigation3d::engine::tile_from_nav_mesh(&mesh, coordinate, 10.0),
            );
        }
    }
    let mut random = sample_seed;
    let mut next = || {
        random = random
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        random
    };
    let paths = (0..100)
        .map(|_| {
            let start_value = next();
            let goal_value = next();
            (
                Vec3::new(
                    (start_value as u32 % 95) as f32 + 1.0,
                    0.0,
                    ((start_value >> 32) as u32 % 95) as f32 + 1.0,
                ),
                Vec3::new(
                    (goal_value as u32 % 95) as f32 + 1.0,
                    0.0,
                    ((goal_value >> 32) as u32 % 95) as f32 + 1.0,
                ),
            )
        })
        .collect();
    (TiledNavMeshQuery::new(Arc::new(tiled)), paths)
}

fn benchmark_suite(c: &mut Criterion<acacia_benchmark_support::Instructions>) {
    if std::env::var_os("ACACIA_BENCH_RUN").is_none() {
        return;
    }
    let samples = acacia_benchmark_support::BenchmarkSamples::require(&["sample-3d-minimal"])
        .expect("sample-3d-minimal sample must be valid before navigation benchmarks run");
    let sample_seed = samples.workload_seed("sample-3d-minimal").unwrap();
    let sample_offset = (sample_seed % 31) as f32 / 100.0;
    let mut group = c.benchmark_group("navigation");
    criterion_parameterized_cases!(
        group,
        [
            ("navigation.rvo-step.100-agents", 100_usize),
            ("navigation.rvo-step.1000-agents", 1_000_usize),
        ],
        |b, &count| {
            b.iter_batched(
                || rvo_fixture(count, sample_offset),
                |mut simulation| {
                    simulation.step(0.016);
                    std::hint::black_box(simulation.agent_count());
                },
                BatchSize::LargeInput,
            );
        }
    );

    let path_query = NavMeshQuery3D::new(Arc::new(triangle_grid_nav_mesh(32, 32)));
    criterion_case!(group, "navigation.pathfind.1000-polygons", |b| {
        b.iter(|| {
            std::hint::black_box(path_query.find_path(
                Vec3::new(0.5 + sample_offset, 0.0, 0.5 + sample_offset),
                Vec3::new(31.5 - sample_offset, 0.0, 31.5 - sample_offset),
            ));
        });
    });
    criterion_case!(group, "navigation.bake.10000-triangles", |b| {
        b.iter_batched(
            || dense_bake_fixture(sample_offset),
            |(builder, agent, settings)| {
                std::hint::black_box(
                    acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("dense bake"),
                );
            },
            BatchSize::LargeInput,
        );
    });
    criterion_case!(group, "navigation.recarve.100-obstacles", |b| {
        b.iter_batched(
            || recarve_fixture(sample_seed),
            |(mut world, footprints)| {
                acacia_navigation3d::engine::recarve(&mut world, NavAgentTypeId(0), &footprints);
                std::hint::black_box(world.nav_mesh_generation(NavAgentTypeId(0)));
            },
            BatchSize::LargeInput,
        );
    });
    criterion_case!(group, "navigation.full-bake.with-obstacle", |b| {
        b.iter_batched(
            || obstacle_bake_fixture(sample_offset),
            |(builder, agent, settings)| {
                std::hint::black_box(
                    acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("obstacle bake"),
                );
            },
            BatchSize::LargeInput,
        );
    });
    criterion_case!(group, "navigation.rebake.full", |b| {
        b.iter_batched(
            || rebake_fixture(sample_offset),
            |fixture| {
                std::hint::black_box(
                    acacia_navigation3d::engine::builder_bake(&fixture.builder, &fixture.agent, &fixture.settings)
                        .expect("full rebake"),
                );
            },
            BatchSize::LargeInput,
        );
    });
    criterion_case!(group, "navigation.rebake.incremental", |b| {
        b.iter_batched(
            || rebake_fixture(sample_offset),
            |fixture| {
                std::hint::black_box(
                    rebake_region(
                        &fixture.builder,
                        &fixture.agent,
                        &fixture.settings,
                        &fixture.initial,
                        fixture.dirty,
                    )
                    .expect("incremental rebake"),
                );
            },
            BatchSize::LargeInput,
        );
    });

    let (tiled_query, paths) = tiled_fixture(sample_seed);
    criterion_case!(group, "navigation.tiled-pathfind.10x10-grid", |b| {
        b.iter(|| {
            let completed = paths
                .iter()
                .filter(|(start, goal)| !tiled_query.find_path(start.to_script(), goal.to_script()).is_empty())
                .count();
            std::hint::black_box(completed);
        });
    });
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);

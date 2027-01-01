//! Instruction counts for what a game pays 2D navigation for: baking its
//! level, moving an obstacle, finding paths, and the frames of its agents,
//! driven through `NavigationPlugin2D` one 60 Hz frame at a time, so every
//! frame runs one fixed step.
//!
//! The level is a square floor crossed by roads, with one obstacle in each
//! cell of a grid. The counts are the same on any number of cores: only
//! `find_path_async` uses worker threads, and [`assert_one_thread`] fails a
//! target that started one.

use acacia_core::engine::{ToGlam, ToScript, script_slice};
use acacia_core::{Entity, Vector2};
use std::hint::black_box;

use acacia_app::{App, DefaultPlugins, Time};
use acacia_benchmark_support::{Instructions, criterion_parameterized_cases};
use acacia_ecs::{DEFAULT_FIXED_DELTA_SECS, FixedTimestep, Transform2D};
use acacia_navigation::agent_type::{AgentType, NavAgentTypeId};
use acacia_navigation::area::NavAreaId;
use acacia_navigation2d::{
    Avoidance2D, NavMeshAgent2D, NavMeshBakeSettings2D, NavMeshBuilder2D, NavMeshObstacle2D, NavMeshSurface2D,
    NavigationPlugin2D, NavigationWorld2D, ObstacleShape2D, engine,
};
use acacia_node::NodePlugin;
use criterion::{Criterion, criterion_main};
use glam::Vec2;

const AGENT: NavAgentTypeId = NavAgentTypeId::new(0);
/// The area of the roads, which a game makes cheaper to walk.
fn road_area() -> NavAreaId {
    NavAreaId::new(3).unwrap()
}
/// The side of a cell of the level, with an obstacle at its middle.
const CELL: f32 = 10.0;
/// Fixed steps a frame case counts.
const STEPS: u64 = 10;
/// Paths a query case finds.
const PATHS: usize = 100;
/// How far from the middle of a cell an agent stands: clear of the obstacle.
const RING: f32 = 4.0;

fn rectangle(min: Vec2, max: Vec2) -> Vec<Vec2> {
    vec![min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)]
}

/// A level of `cells` by `cells`.
#[derive(Clone, Copy)]
struct Level {
    cells: usize,
}

impl Level {
    fn obstacle_count(self) -> usize {
        self.cells * self.cells
    }

    fn size(self) -> f32 {
        self.cells as f32 * CELL
    }

    fn floor(self) -> Vec<Vec2> {
        rectangle(Vec2::ZERO, Vec2::splat(self.size()))
    }

    /// A road along every fifth row of cells.
    fn roads(self) -> impl Iterator<Item = Vec<Vec2>> {
        (0..self.cells).step_by(5).map(move |row| {
            let bottom = row as f32 * CELL - 1.0;
            rectangle(Vec2::new(0.0, bottom.max(0.0)), Vec2::new(self.size(), bottom + 2.0))
        })
    }

    fn cell_middle(self, index: usize) -> Vec2 {
        (Vec2::new((index % self.cells) as f32, (index / self.cells) as f32) + 0.5) * CELL
    }

    /// Where the obstacle of cell `index` stands: off the middle, by a
    /// different way in each cell of a block of 7.
    fn obstacle_position(self, index: usize) -> Vec2 {
        self.cell_middle(index) + Vec2::from_angle(index as f32 * 0.9) * ((index % 7) as f32 / 7.0)
    }

    fn obstacle_rotation(index: usize) -> f32 {
        (index % 11) as f32 * 0.3
    }

    fn builder(self) -> NavMeshBuilder2D {
        let mut builder = NavMeshBuilder2D::new();
        builder.add_outline(script_slice(&self.floor()), NavAreaId::WALKABLE);
        for road in self.roads() {
            builder.add_outline(script_slice(&road), road_area());
        }
        for index in 0..self.obstacle_count() {
            let at = self.obstacle_position(index);
            match index % 3 {
                0 => builder.add_obstacle_box(at.to_script(), Vector2::new(2.0, 1.0), Self::obstacle_rotation(index)),
                1 => builder.add_obstacle_circle(at.to_script(), 1.5),
                _ => builder.add_obstacle_polygon(&[
                    (at + Vec2::new(-1.5, -1.0)).to_script(),
                    (at + Vec2::X * 2.0).to_script(),
                    (at + Vec2::Y * 1.5).to_script(),
                ]),
            }
        }
        builder
    }
}

/// A running game with the level in its scene.
struct Game {
    app: App,
    level: Level,
    obstacles: Vec<Entity>,
}

impl Game {
    /// The obstacles are baked into the level's navmesh, or with `carve` cut
    /// out of it as they move. The first frames bake the level.
    fn new(cells: usize, carve: bool) -> Self {
        let level = Level { cells };
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.add_plugin(NodePlugin);
        app.add_plugin(NavigationPlugin2D);
        let mut surface = |outline, area| {
            let entity = place(&mut app, Vec2::ZERO, 0.0);
            let surface = NavMeshSurface2D::default()
                .with_outline(outline)
                .with_area_override(Some(area));
            app.world.insert(entity, surface);
        };
        surface(level.floor().to_script(), NavAreaId::WALKABLE);
        for road in level.roads() {
            surface(road.to_script(), road_area());
        }
        let obstacles = (0..level.obstacle_count())
            .map(|index| {
                // Only round obstacles carve in this number: the mesh that
                // so many carved boxes leave is refused as invalid.
                let shape = if index % 2 == 0 && !carve {
                    ObstacleShape2D::box_shape(Vector2::new(2.0, 1.0))
                } else {
                    ObstacleShape2D::circle(1.5)
                };
                let entity = place(
                    &mut app,
                    level.obstacle_position(index),
                    Level::obstacle_rotation(index),
                );
                app.world.insert(
                    entity,
                    NavMeshObstacle2D::default()
                        .with_shape(shape)
                        .unwrap()
                        .with_carve(carve),
                );
                entity
            })
            .collect();
        let mut game = Self { app, level, obstacles };
        game.frames(2);
        assert!(
            game.polygons() > level.obstacle_count(),
            "the level is baked around its obstacles"
        );
        game
    }

    fn frame(&mut self) {
        acacia_app::engine::TimeState::of_mut(&mut self.app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(DEFAULT_FIXED_DELTA_SECS);
        self.app.update();
    }

    fn frames(&mut self, count: u64) {
        for _ in 0..count {
            self.frame();
        }
    }

    fn fixed_steps(&self) -> u64 {
        self.app.world.resource::<FixedTimestep>().tick_count
    }

    /// How often the navmesh was replaced.
    fn generation(&self) -> u32 {
        self.app
            .world
            .resource::<NavigationWorld2D>()
            .nav_mesh_generation(AGENT)
    }

    fn polygons(&self) -> usize {
        engine::nav_mesh_stats(&self.app.world.resource::<NavigationWorld2D>(), AGENT)
            .map_or(0, |stats| stats.polygon_count as usize)
    }

    /// Move the first obstacle, as a game does between two fixed steps: the
    /// next step sees where it went.
    fn move_obstacle(&mut self) {
        {
            let mut transform = self
                .app
                .world
                .get_component_mut::<Transform2D>(self.obstacles[0])
                .expect("an obstacle keeps its transform");
            let position = transform.local_position();
            transform.set_local_position((position.to_glam() + Vec2::X).to_script());
        }
        self.app.world.propagate_transforms_2d();
    }

    /// `per_cell` agents around the obstacle of each cell. With `walk`, each
    /// is on its way to the other side of the level.
    fn spawn_agents(&mut self, per_cell: usize, walk: bool) -> Vec<Entity> {
        let level = self.level;
        let mut agents = Vec::with_capacity(level.obstacle_count() * per_cell);
        for cell in 0..level.obstacle_count() {
            for index in 0..per_cell {
                let turn = (cell % 5) as f32 * 0.2 + index as f32 * std::f32::consts::TAU / per_cell as f32;
                let position = level.cell_middle(cell) + Vec2::from_angle(turn) * RING;
                let mut agent = NavMeshAgent2D::default();
                if walk {
                    let across = (position.x + level.size() / 2.0) % level.size();
                    assert!(agent.set_destination(Vector2::new(across, position.y)).unwrap());
                }
                let entity = place(&mut self.app, position, 0.0);
                self.app.world.insert(entity, agent);
                agents.push(entity);
            }
        }
        self.frames(5);
        agents
    }

    fn agents_in_avoidance(&self) -> usize {
        self.app.world.resource::<Avoidance2D>().simulation.agent_count()
    }

    fn positions(&self, entities: &[Entity]) -> Vec<Vec2> {
        entities
            .iter()
            .map(|&entity| {
                self.app
                    .world
                    .get_component::<Transform2D>(entity)
                    .expect("an agent keeps its transform")
                    .local_position()
                    .to_glam()
            })
            .collect()
    }

    fn agent_has_path(&self, entity: Entity) -> bool {
        self.app
            .world
            .get_component::<NavMeshAgent2D>(entity)
            .expect("an agent keeps its component")
            .has_path()
    }
}

fn place(app: &mut App, position: Vec2, rotation: f32) -> Entity {
    let entity = app.world.spawn();
    let mut transform = Transform2D::identity().with_local_position(position.to_script());
    transform.set_local_rotation(rotation);
    app.world.insert(entity, transform);
    app.world.insert(entity, transform.to_world());
    entity
}

fn bake_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("navigation2d/bake");
    criterion_parameterized_cases!(
        group,
        [
            ("navigation2d.bake.25-obstacles", 5_usize),
            ("navigation2d.bake.400-obstacles", 20_usize),
        ],
        |b, &cells: &usize| {
            let level = Level { cells };
            let builder = level.builder();
            let (agent, settings) = (AgentType::default(), NavMeshBakeSettings2D::default());
            let mut polygons = 0;
            b.iter(|| {
                let mesh = engine::builder_bake(&builder, &agent, &settings).expect("the level bakes");
                polygons = black_box(mesh).polygons().len();
            });
            assert!(polygons > level.obstacle_count(), "the obstacles split the floor");
        },
    );
    criterion_parameterized_cases!(
        group,
        [
            ("navigation2d.rebake.one-of-100-moved", false),
            ("navigation2d.recarve.one-of-100-moved", true),
        ],
        |b, &carve: &bool| {
            let mut game = Game::new(10, carve);
            game.move_obstacle();
            let before = game.generation();
            b.iter(|| game.frame());
            assert_eq!(
                game.generation(),
                before + 1,
                "the obstacle's move replaces the navmesh"
            );
        },
    );
    criterion_parameterized_cases!(
        group,
        [
            ("navigation2d.still.100-baked-obstacles", false),
            ("navigation2d.still.100-carving-obstacles", true),
        ],
        |b, &carve: &bool| {
            let mut game = Game::new(10, carve);
            let (generation, steps) = (game.generation(), game.fixed_steps());
            b.iter(|| game.frames(STEPS));
            assert_eq!(game.fixed_steps(), steps + STEPS);
            assert_eq!(game.generation(), generation, "nothing moved, so the navmesh stays");
        },
    );
    group.finish();
}

fn path_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("navigation2d/pathfind");
    criterion_parameterized_cases!(
        group,
        [
            ("navigation2d.pathfind.25-obstacles", 5_usize),
            ("navigation2d.pathfind.400-obstacles", 20_usize),
        ],
        |b, &cells: &usize| {
            let game = Game::new(cells, false);
            let mut random = 1_u32;
            // A corner of a cell inside the level, where no obstacle reaches.
            let mut corner = || {
                random = random.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                1 + (random >> 16) as usize % (cells - 1)
            };
            let mut point = || Vec2::new(corner() as f32, corner() as f32) * CELL;
            let ends: Vec<_> = std::iter::repeat_with(|| (point(), point()))
                .filter(|(start, goal)| start != goal)
                .take(PATHS)
                .collect();
            let world = game.app.world.resource::<NavigationWorld2D>();
            let mut complete = 0;
            b.iter(|| {
                complete = ends
                    .iter()
                    .filter(|&&(start, goal)| {
                        black_box(world.find_path(start.to_script(), goal.to_script(), AGENT)).is_complete()
                    })
                    .count();
            });
            assert_eq!(complete, PATHS, "every corner reaches every other");
        },
    );
    group.finish();
}

fn agent_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("navigation2d/agents");
    criterion_parameterized_cases!(
        group,
        [
            ("navigation2d.agents.following.100", 1_usize),
            ("navigation2d.agents.following.1000", 10_usize),
        ],
        |b, &per_cell: &usize| {
            let mut game = Game::new(10, false);
            let agents = game.spawn_agents(per_cell, true);
            let (before, steps) = (game.positions(&agents), game.fixed_steps());
            b.iter(|| game.frames(STEPS));
            assert_eq!(game.fixed_steps(), steps + STEPS);
            assert_eq!(game.agents_in_avoidance(), agents.len());
            assert!(agents.iter().all(|&agent| game.agent_has_path(agent)));
            let moved = before
                .iter()
                .zip(game.positions(&agents))
                .filter(|(before, after)| before.distance(*after) > 0.01)
                .count();
            assert!(moved * 10 > agents.len() * 9, "only {moved} agents moved");
        },
    );
    criterion_parameterized_cases!(
        group,
        [
            ("navigation2d.agents.standing.100", 1_usize),
            ("navigation2d.agents.standing.1000", 10_usize),
        ],
        |b, &per_cell: &usize| {
            let mut game = Game::new(10, false);
            let agents = game.spawn_agents(per_cell, false);
            let (before, steps) = (game.positions(&agents), game.fixed_steps());
            b.iter(|| game.frames(STEPS));
            assert_eq!(game.fixed_steps(), steps + STEPS);
            assert_eq!(game.agents_in_avoidance(), agents.len());
            assert_eq!(game.positions(&agents), before, "an agent without a destination moved");
        },
    );
    group.finish();
}

/// Work shared out to a pool would be split by the number of cores, and so
/// would its count. A pool's threads outlive the work, so they show here.
fn assert_one_thread() {
    let threads = std::fs::read_dir("/proc/self/task").expect("Linux lists the threads of a process");
    assert_eq!(threads.count(), 1, "the frames ran on a worker pool");
}

fn benchmark_suite(c: &mut Criterion<Instructions>) {
    bake_cases(c);
    path_cases(c);
    agent_cases(c);
    assert_one_thread();
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);

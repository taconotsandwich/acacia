//! Instruction counts for the CPU side of 2D lights: a frame of a game with
//! `LightPlugin2D`, which gathers the edges of the shadow casters each light
//! reaches. The upload of the lights themselves needs a graphics device and
//! is not in these counts.
//!
//! The counts are the same on any number of cores: `acacia-ecs` is built
//! without its `parallel` feature, so the systems run on the thread that
//! drives the frame. [`assert_one_thread`] fails a target that started
//! another.

use acacia_app::{App, DefaultPlugins, Time};
use acacia_benchmark_support::{Instructions, criterion_parameterized_cases};
use acacia_core::Entity;
use acacia_ecs::{Transform2D, WorldTransform2D};
use acacia_light2d::frame_prep::SHADOW_LIGHT_SOFT_CAP;
use acacia_light2d::shadow::ShadowLightSlot;
use acacia_light2d::{LightPlugin2D, PointLight2D, ShadowCaster, ShadowPreparedFrame};
use acacia_node::NodePlugin;
use criterion::{Criterion, criterion_main};
use glam::Vec2;

const DT: f32 = 1.0 / 60.0;
const RADIUS: f32 = 5.0;
/// The distance between two lights, too far for one to reach the casters of
/// the other.
const SPACING: f32 = 20.0;
/// Boxes around each light, all within its reach.
const CASTERS_PER_LIGHT: usize = 4;
const EDGES_PER_CASTER: usize = 4;
/// How far a moved light and its casters go.
const STEP: Vec2 = Vec2::new(0.5, 0.25);

/// Where the shadow casters stand.
#[derive(Clone, Copy, PartialEq)]
enum Casters {
    None,
    /// Around every light.
    Near,
    /// Out of reach of every light but the last [`SHADOW_LIGHT_SOFT_CAP`],
    /// so the frame looks through every light and every edge.
    NearTheLastLights,
}

struct Game {
    app: App,
    lights: Vec<Entity>,
    casters: Vec<Entity>,
}

impl Game {
    fn new(light_count: usize, casters: Casters) -> Self {
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.add_plugin(NodePlugin);
        app.add_plugin(LightPlugin2D);
        let mut game = Self {
            app,
            lights: Vec::with_capacity(light_count),
            casters: Vec::new(),
        };
        for index in 0..light_count {
            let at = Vec2::new((index % 16) as f32, (index / 16) as f32) * SPACING;
            let light = game.place(at);
            let point = PointLight2D::default()
                .with_radius(RADIUS)
                .expect("the radius of a light is valid");
            game.app.world.insert(light, point);
            game.lights.push(light);
            if casters == Casters::None {
                continue;
            }
            let in_reach = casters == Casters::Near || index + SHADOW_LIGHT_SOFT_CAP >= light_count;
            let around = if in_reach { at } else { at - Vec2::X * 10_000.0 };
            for corner in [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y] {
                let caster = game.place(around + corner * 2.0);
                let half = 0.5;
                game.app.world.insert(
                    caster,
                    ShadowCaster::default()
                        .with_shape(vec![
                            Vec2::new(-half, -half),
                            Vec2::new(half, -half),
                            Vec2::new(half, half),
                            Vec2::new(-half, half),
                        ])
                        .expect("shadow caster vertices are finite"),
                );
                game.casters.push(caster);
            }
        }
        game.frame();
        game
    }

    fn place(&mut self, position: Vec2) -> Entity {
        let entity = self.app.world.spawn();
        let transform = Transform2D::identity().with_local_position(position);
        self.app.world.insert(entity, transform);
        self.app.world.insert(entity, transform.to_world());
        entity
    }

    fn frame(&mut self) {
        acacia_app::engine::TimeState::of_mut(&mut self.app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(DT);
        self.app.update();
    }

    /// Move every light and caster, as a game does before the frame that
    /// draws them.
    fn move_all(&mut self) {
        for &entity in self.lights.iter().chain(&self.casters) {
            let mut transform = self
                .app
                .world
                .get_component_mut::<Transform2D>(entity)
                .expect("an entity keeps its transform");
            let position = transform.local_position();
            transform.set_local_position(position + STEP);
        }
    }

    /// Assert that the frame placed every light and caster where the game put
    /// it, and gathered the shadows of `lights` with every edge in reach.
    fn assert_prepared(&self, lights: &[Entity]) {
        let world = &self.app.world;
        for &entity in self.lights.iter().chain(&self.casters) {
            let placed = world
                .get_component::<WorldTransform2D>(entity)
                .expect("an entity keeps its place in the world");
            assert_eq!(placed.position(), self.position(entity));
        }
        let prepared = world.resource::<ShadowPreparedFrame>();
        assert_eq!(prepared.light_entities, lights);
        assert_eq!(
            prepared.edges.len(),
            lights.len() * CASTERS_PER_LIGHT * EDGES_PER_CASTER
        );
    }

    /// Assert that the shadows stand where their lights do. Only true of
    /// lights that rested for a frame: no order between the systems says
    /// that a frame places its lights before it gathers their shadows.
    fn assert_shadows_in_place(&self) {
        let prepared = self.app.world.resource::<ShadowPreparedFrame>();
        for (&light, slot) in prepared.light_entities.iter().zip(&prepared.light_slots) {
            assert_eq!(*slot, ShadowLightSlot::new(self.position(light), RADIUS));
        }
    }

    fn position(&self, entity: Entity) -> Vec2 {
        self.app
            .world
            .get_component::<Transform2D>(entity)
            .expect("an entity keeps its transform")
            .local_position()
    }

    /// Empty the prepared frame, so that what it holds next is the work of
    /// the counted frame.
    fn forget_shadows(&mut self) {
        self.app.world.resource_mut::<ShadowPreparedFrame>().clear();
    }
}

fn frame_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("light2d/shadow-frame");
    criterion_parameterized_cases!(
        group,
        [
            ("light2d.shadow-frame.still.16", (16_usize, false)),
            ("light2d.shadow-frame.still.256", (256_usize, false)),
            ("light2d.shadow-frame.moved.16", (16_usize, true)),
            ("light2d.shadow-frame.moved.256", (256_usize, true)),
        ],
        |b, &(lights, moved): &(usize, bool)| {
            let mut game = Game::new(lights, Casters::Near);
            if moved {
                game.move_all();
            }
            game.forget_shadows();
            b.iter(|| game.frame());
            game.assert_prepared(&game.lights[..SHADOW_LIGHT_SOFT_CAP]);
            game.frame();
            game.assert_shadows_in_place();
        },
    );
    criterion_parameterized_cases!(
        group,
        [
            ("light2d.shadow-frame.far-casters.256", Casters::NearTheLastLights),
            ("light2d.shadow-frame.no-casters.256", Casters::None),
        ],
        |b, &casters: &Casters| {
            let mut game = Game::new(256, casters);
            game.forget_shadows();
            b.iter(|| game.frame());
            if casters == Casters::None {
                assert!(game.casters.is_empty());
                game.assert_prepared(&[]);
            } else {
                game.assert_prepared(&game.lights[game.lights.len() - SHADOW_LIGHT_SOFT_CAP..]);
            }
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
    frame_cases(c);
    assert_one_thread();
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);

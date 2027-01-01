//! Instruction counts for what a game pays particle effects for on the CPU,
//! driven through `ParticlePlugin2D` one 60 Hz frame at a time, so every
//! frame runs the budget, culling, simulation and event systems. A 3D
//! emitter runs the same simulation code over a wider vector.
//!
//! The counts are the same on any number of cores: `acacia-ecs` is built
//! without its `parallel` feature, so the systems run on the thread that
//! drives the frame. [`assert_one_thread`] fails a case that started another.

use acacia_app::{App, DefaultPlugins, Time};
use acacia_benchmark_support::{Instructions, criterion_case, criterion_parameterized_cases};
use acacia_core::{Asset, AssetId, AssetRef, AssetState, Entity, Vector2};
use acacia_ecs::Transform2D;
use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
use acacia_loader::{AssetServer, MemoryProvider, TomlCatalog};
use acacia_node::NodePlugin;
use acacia_particles2d::{CpuParticleSystem2D, ParticlePlugin2D};
use acacia_render2d::{Camera2D, PixelsPerUnit, ScreenSize};
use acacia_vfx::{ParticleEffect, ParticleFinishedAction};
use criterion::{Criterion, criterion_main};
use uuid::Uuid;

const DT: f32 = 1.0 / 60.0;
/// Frames a case counts. Several, so that the frame in which an emitter's
/// rate adds up to one particle more does not decide the count.
const FRAMES: usize = 10;
/// Seconds a particle of the steady effects lives, and the length of their
/// emission cycle. A prewarmed effect has run one cycle, so it starts with
/// every particle its rate keeps alive.
const LIFETIME: usize = 2;
const EFFECT: AssetId = AssetId::from_uuid(Uuid::from_u128(1));
const CHILD_EFFECT: AssetId = AssetId::from_uuid(Uuid::from_u128(2));
/// The children alive once an emitter that releases them is in its stride.
const CHILDREN: usize = 800;
/// Outside the 1920x1080 view of a camera at the origin.
const OUT_OF_VIEW: Vector2 = Vector2::new(1_000.0, 0.0);

/// What an effect with falling, slowing, shrinking and fading particles
/// authors after its `[lifecycle]` and `[emission]`.
const LOOK: &str = r#"
[shape]
type = "Circle"
radius = 0.5

[initial]
lifetime = 2.0
speed = { mode = "Range", min = 0.5, max = 1.5 }
size = { mode = "Range", min = 0.05, max = 0.1 }
angular_velocity = { mode = "Range", min = -1.0, max = 1.0 }
color = [1.0, 0.85, 0.4, 1.0]

[[modifiers]]
type = "Gravity"

[[modifiers]]
type = "LinearDrag"
drag = 1.5

[[modifiers]]
type = "SizeOverLifetime"
size = { mode = "Curve", curve = { keys = [{ time = 0.0, value = 1.0 }, { time = 1.0, value = 0.0 }] } }

[[modifiers]]
type = "ColorOverLifetime"
color = { mode = "Gradient", gradient = { keys = [
    { time = 0.0, value = [1.0, 1.0, 1.0, 1.0] },
    { time = 1.0, value = [1.0, 0.3, 0.0, 0.0] },
] } }
"#;

const NOISE: &str = r#"
[[modifiers]]
type = "Noise"
amplitude = 0.4
frequency = 0.8
octaves = 2
"#;

const TRAIL: &str = r#"
[render]
mode = "Trail"
trail = { lifetime = 0.4 }
"#;

const FROZEN_OFF_SCREEN: &str = r"
[culling]
simulate_off_screen = false
";

/// An effect that keeps `live` particles alive, with `extra` sections.
fn steady(live: usize, extra: &str) -> String {
    let (rate, room) = (live / LIFETIME, live + live / 4);
    format!(
        r#"
type = "acacia.vfx.particleeffect"
schema = 0

[lifecycle]
duration = {LIFETIME}.0
looping = true
prewarm = true
max_particles = {room}

[emission]
rate_over_time = {rate}.0
{LOOK}{extra}"#
    )
}

/// An effect that throws `count` particles out at once and is over when they
/// have lived.
fn burst(count: usize) -> String {
    format!(
        r#"
type = "acacia.vfx.particleeffect"
schema = 0

[lifecycle]
duration = 0.5
looping = false
max_particles = {count}

[emission]
rate_over_time = 0.0
bursts = [{{ time = 0.0, count = {count}.0 }}]
{LOOK}"#
    )
}

/// An effect whose every dying particle releases `count` of
/// [`CHILD_EFFECT`].
fn releases_on_death(count: usize) -> String {
    format!(
        r#"
[[sub_emitters]]
event = "Death"
effect = "{CHILD_EFFECT}"
count = {count}
"#
    )
}

/// A game with `effect` loaded, and its camera at the origin.
fn game(effect: &str) -> (App, Entity) {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_plugin(NodePlugin);
    // An emitter releases children up to the capacity of their effect, whose
    // own emission does not run.
    let child = steady(CHILDREN, "");
    app.add_resource(serving(&[(EFFECT, effect), (CHILD_EFFECT, &child)]));
    app.add_plugin(ParticlePlugin2D);
    app.add_resource(ScreenSize::new(1_920, 1_080));
    app.add_resource(PixelsPerUnit::default());
    let handle = {
        let server = app.world.resource::<AssetServer>();
        let handle = server.load::<ParticleEffect>(EFFECT);
        // An effect is loaded once the effects it names are.
        server.process_dependencies();
        handle
    };
    assert_eq!(
        handle.state(),
        AssetState::Loaded,
        "{:?}",
        acacia_loader::engine::handle_error(&handle)
    );
    let camera = place(&mut app, Vector2::ZERO);
    app.world.insert(camera, Camera2D::default());
    (app, camera)
}

/// An asset server with `documents` in its catalog, where an effect finds
/// the effects it names.
fn serving(documents: &[(AssetId, &str)]) -> AssetServer {
    let mut provider = MemoryProvider::new();
    let mut catalog =
        format!("schema = {TOML_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n");
    for (id, document) in documents {
        let value: acacia_binary::Value = toml::from_str(document).expect("the effect is TOML");
        let bytes = acacia_binary::binary_value::encode(&value).expect("the effect encodes");
        provider.insert(*id, bytes);
        catalog.push_str(&format!(
            "[[entries]]\nasset_id = \"{id}\"\ntype_name = \"{}\"\ncontent_group = 1\n\
             offset = 0\ncompressed_size = 0\nuncompressed_size = 0\n\
             keys = [\"project://assets/{id}.acaciadata\"]\n",
            ParticleEffect::TYPE_NAME
        ));
    }
    let mut server = AssetServer::new();
    server.add_provider(provider);
    server.add_catalog(TomlCatalog::from_toml(&catalog).expect("the catalog parses"));
    server
}

fn place(app: &mut App, position: Vector2) -> Entity {
    let entity = app.world.spawn();
    let transform = Transform2D::identity().with_local_position(position);
    app.world.insert(entity, transform);
    app.world.insert(entity, transform.to_world());
    entity
}

/// `count` emitters in rows inside the camera's view, each with a seed of
/// its own.
fn emitters(app: &mut App, count: usize, finished: ParticleFinishedAction) -> Vec<Entity> {
    const ROW: usize = 40;
    (0..count)
        .map(|index| {
            let (column, row) = ((index % ROW) as f32, (index / ROW) as f32);
            let entity = place(app, Vector2::new(column * 0.4 - 8.0, row * 0.3 - 4.0));
            let system = CpuParticleSystem2D::from_ref(AssetRef::new(EFFECT))
                .with_seed(index as u64 + 1)
                .with_finished_action(finished);
            app.world.insert(entity, system);
            entity
        })
        .collect()
}

fn frame(app: &mut App) {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(DT);
    app.update();
}

fn frames(app: &mut App, count: usize) {
    for _ in 0..count {
        frame(app);
    }
}

fn emitter<T>(app: &App, entity: Entity, read: impl FnOnce(&CpuParticleSystem2D) -> T) -> T {
    let system = app
        .world
        .get_component::<CpuParticleSystem2D>(entity)
        .expect("a live emitter keeps its system");
    read(&system)
}

fn live(app: &App, entities: &[Entity]) -> usize {
    entities
        .iter()
        .map(|&entity| emitter(app, entity, CpuParticleSystem2D::particle_count) as usize)
        .sum()
}

/// The age of every live particle.
fn ages(app: &App, entities: &[Entity]) -> Vec<f32> {
    entities
        .iter()
        .flat_map(|&entity| {
            emitter(app, entity, |system| {
                system.particles().map(|particle| particle.age).collect::<Vec<_>>()
            })
        })
        .collect()
}

/// `count` emitters of `effect` that together have `expected` particles
/// alive, a frame after they started.
fn playing(effect: &str, count: usize, expected: usize) -> (App, Vec<Entity>) {
    let (mut app, _) = game(effect);
    let entities = emitters(&mut app, count, ParticleFinishedAction::None);
    frame(&mut app);
    assert_live(&app, &entities, expected);
    (app, entities)
}

fn assert_live(app: &App, entities: &[Entity], expected: usize) {
    let live = live(app, entities);
    assert!(
        live.abs_diff(expected) * 20 <= expected,
        "{live} of {expected} particles are alive"
    );
}

/// The measured frames kept `expected` particles alive and replaced those
/// whose time was up.
fn assert_simulated(app: &App, entities: &[Entity], expected: usize) {
    assert_live(app, entities, expected);
    let measured = FRAMES as f32 * DT;
    let born = ages(app, entities)
        .iter()
        .filter(|&&age| age < measured + DT / 2.0)
        .count();
    let due = expected as f32 * measured / LIFETIME as f32;
    assert!(
        born as f32 > due * 0.9,
        "{born} of {due} particles were born in the measured frames"
    );
}

fn simulate_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("vfx/simulate");
    criterion_parameterized_cases!(
        group,
        [
            ("vfx.simulate.one-emitter.1000", (1_usize, 1_000_usize, "")),
            ("vfx.simulate.one-emitter.10000", (1_usize, 10_000_usize, "")),
            ("vfx.simulate.200-emitters.10000", (200_usize, 10_000_usize, "")),
            ("vfx.simulate.noise.1000", (1_usize, 1_000_usize, NOISE)),
            ("vfx.simulate.trails.1000", (1_usize, 1_000_usize, TRAIL)),
        ],
        |b, &(count, particles, extra): &(usize, usize, &str)| {
            let (mut app, entities) = playing(&steady(particles / count, extra), count, particles);
            b.iter(|| frames(&mut app, FRAMES));
            assert_simulated(&app, &entities, particles);
        },
    );
    criterion_case!(group, "vfx.simulate.sub-emitters.1000", |b| {
        const PARENTS: usize = 200;
        let effect = steady(PARENTS, &releases_on_death(CHILDREN / PARENTS));
        let (mut app, entities) = playing(&effect, 1, PARENTS);
        // A prewarm releases no children: they live as long as their parents,
        // so one lifetime of frames fills them up.
        frames(&mut app, LIFETIME * 60);
        b.iter(|| frames(&mut app, FRAMES));
        assert_simulated(&app, &entities, PARENTS);
        let children = emitter(&app, entities[0], CpuParticleSystem2D::sub_emitter_particle_count) as usize;
        assert!(
            children.abs_diff(CHILDREN) * 10 <= CHILDREN,
            "{children} children are alive"
        );
    });
    group.finish();
}

/// Starting and ending effects: explosions, hits and pickups that a game
/// spawns, lets play once and has destroy themselves.
fn lifecycle_cases(c: &mut Criterion<Instructions>) {
    const EFFECTS: usize = 200;
    const PARTICLES: usize = 50;
    let mut group = c.benchmark_group("vfx/lifecycle");
    criterion_case!(group, "vfx.start.200", |b| {
        let (mut app, _) = game(&burst(PARTICLES));
        // The first emitter of an effect compiles it for all that follow.
        emitters(&mut app, 1, ParticleFinishedAction::None);
        frame(&mut app);
        let entities = emitters(&mut app, EFFECTS, ParticleFinishedAction::Destroy);
        assert_eq!(live(&app, &entities), 0);
        b.iter(|| frame(&mut app));
        assert_eq!(live(&app, &entities), EFFECTS * PARTICLES);
    });
    criterion_case!(group, "vfx.end.200", |b| {
        let (mut app, _) = game(&burst(PARTICLES));
        let entities = emitters(&mut app, EFFECTS, ParticleFinishedAction::Destroy);
        frame(&mut app);
        assert_eq!(live(&app, &entities), EFFECTS * PARTICLES);
        // An effect ends on the frame after its last particle died.
        while live(&app, &entities) > 0 {
            frame(&mut app);
        }
        assert!(entities.iter().all(|&entity| app.world.is_alive(entity)));
        b.iter(|| frame(&mut app));
        assert!(entities.iter().all(|&entity| !app.world.is_alive(entity)));
    });
    group.finish();
}

fn idle_cases(c: &mut Criterion<Instructions>) {
    const EFFECTS: usize = 1_000;
    const PARTICLES: usize = 10;
    let mut group = c.benchmark_group("vfx/idle");
    criterion_case!(group, "vfx.idle.finished.1000", |b| {
        let (mut app, _) = game(&burst(PARTICLES));
        let entities = emitters(&mut app, EFFECTS, ParticleFinishedAction::None);
        frame(&mut app);
        assert_eq!(live(&app, &entities), EFFECTS * PARTICLES);
        let finished = |app: &App| {
            entities
                .iter()
                .all(|&entity| emitter(app, entity, CpuParticleSystem2D::is_stopped))
        };
        while !finished(&app) {
            frame(&mut app);
        }
        b.iter(|| frames(&mut app, FRAMES));
        assert!(finished(&app), "a finished effect played again");
        assert_eq!(live(&app, &entities), 0);
    });
    criterion_case!(group, "vfx.idle.off-screen.1000", |b| {
        let (mut app, camera) = game(&steady(PARTICLES, FROZEN_OFF_SCREEN));
        let entities = emitters(&mut app, EFFECTS, ParticleFinishedAction::None);
        frame(&mut app);
        assert_live(&app, &entities, EFFECTS * PARTICLES);
        let in_view = ages(&app, &entities);
        frame(&mut app);
        assert_ne!(ages(&app, &entities), in_view, "an effect in view stood still");
        let away = Transform2D::identity().with_local_position(OUT_OF_VIEW);
        app.world.insert(camera, away);
        app.world.insert(camera, away.to_world());
        frame(&mut app);
        let frozen = ages(&app, &entities);
        assert_live(&app, &entities, EFFECTS * PARTICLES);
        b.iter(|| frames(&mut app, FRAMES));
        assert_eq!(ages(&app, &entities), frozen, "an effect out of view went on");
    });
    group.finish();
}

/// Work shared out to a pool would be split by the number of cores, and so
/// would its count. A pool's threads outlive the work, so they show here.
fn assert_one_thread() {
    let threads = std::fs::read_dir("/proc/self/task").expect("Linux lists the threads of a process");
    assert_eq!(threads.count(), 1, "the frames ran on a worker pool");
}

fn benchmark_suite(c: &mut Criterion<Instructions>) {
    simulate_cases(c);
    lifecycle_cases(c);
    idle_cases(c);
    assert_one_thread();
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);

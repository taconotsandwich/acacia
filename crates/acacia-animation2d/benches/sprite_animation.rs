//! Instruction counts for what a game's sprite animations cost the CPU,
//! driven through `AnimationPlugin2D` one 60 Hz frame at a time. Drawing
//! asks each animated sprite for its frame once more, which the resolve case
//! counts by itself: the sprite table that asks needs a graphics device.
//!
//! The counts are the same on any number of cores: `acacia-ecs` is built
//! without its `parallel` feature, so the systems run on the thread that
//! drives the frame. [`assert_one_thread`] fails a target that started
//! another.

use acacia_core::engine::ToScript;
use std::hint::black_box;

use acacia_animation_core::PlaybackDirection;
use acacia_animation2d::{AnimationPlugin2D, SpriteAnimationClip, SpriteAnimator, SpriteAnimatorFinishedEvent, engine};
use acacia_app::{App, DefaultPlugins, Time};
use acacia_benchmark_support::{Instructions, criterion_case, criterion_parameterized_cases};
use acacia_core::{Asset, AssetId, Entity, Rect};
use acacia_ecs::{EventReader, Phase, ResMut, Resource};
use acacia_loader::Handle;
use acacia_node::NodePlugin;
use acacia_render2d::{EffectiveSpriteRegistry, Sprite, SpritePlugin, TextureAtlas};
use criterion::{Criterion, criterion_main};
use glam::Vec2;

const DT: f32 = 1.0 / 60.0;
/// Frames a case counts, long enough for every animation to change its frame
/// at least once.
const FRAMES: u32 = 10;
/// A walk cycle: eight frames, ten a second.
const CLIP_FRAMES: usize = 8;
const FRAME_SECS: f32 = 0.1;

fn loaded<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, value);
    handle
}

fn sprites(atlas: &Handle<TextureAtlas>) -> Vec<Handle<Sprite>> {
    (0..CLIP_FRAMES)
        .map(|frame| {
            let min = Vec2::new(frame as f32 * 32.0, 0.0);
            loaded(acacia_render2d::engine::sprite_from_atlas(
                atlas.clone(),
                Rect::from_min_max(min.to_script(), (min + Vec2::splat(32.0)).to_script()),
                Vec2::splat(0.5),
                100.0,
            ))
        })
        .collect()
}

/// A clip of [`CLIP_FRAMES`] frames that runs `repeats` times, or on and on
/// for zero.
fn clip(sprites: &[Handle<Sprite>], repeats: u32) -> Handle<SpriteAnimationClip> {
    let offsets = (0..=CLIP_FRAMES).map(|frame| frame as f32 * FRAME_SECS).collect();
    loaded(engine::clip_new(
        sprites.to_vec(),
        offsets,
        repeats,
        PlaybackDirection::Forward,
    ))
}

#[derive(Default)]
struct Finished(usize);

impl Resource for Finished {}

fn read_finished(events: EventReader<SpriteAnimatorFinishedEvent>, mut finished: ResMut<Finished>) {
    finished.0 += events.read().len();
}

/// A game with `count` animated sprites and a system that reads which
/// animations finished.
struct Game {
    app: App,
    animated: Vec<Entity>,
    sprites: Vec<Handle<Sprite>>,
}

impl Game {
    /// Each sprite starts at its own time of a clip that runs `repeats`
    /// times.
    fn new(count: usize, repeats: u32) -> Self {
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.add_plugin(NodePlugin);
        app.add_plugin(SpritePlugin);
        app.add_plugin(AnimationPlugin2D);
        app.add_resource(Finished::default());
        app.add_system(Phase::LateUpdate, read_finished);
        let sprites = sprites(&Handle::new(AssetId::new()));
        let clip = clip(&sprites, repeats);
        let animated = (0..count)
            .map(|index| {
                let mut animator = engine::animator_new(clip.clone());
                animator.resume();
                animator.seek((index % 40) as f32 * DT).unwrap();
                let entity = app.world.spawn();
                app.world.insert(
                    entity,
                    acacia_render2d::engine::sprite_renderer_from_handle(sprites[0].clone()),
                );
                let position = Vec2::new((index % 100) as f32, (index / 100) as f32);
                app.world
                    .insert(entity, acacia_ecs::engine::world_transform_2d(position, 0.0, Vec2::ONE));
                app.world.insert(entity, animator);
                entity
            })
            .collect();
        let mut game = Self { app, animated, sprites };
        game.frame();
        game
    }

    fn frame(&mut self) {
        acacia_app::engine::TimeState::of_mut(&mut self.app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(DT);
        self.app.update();
    }

    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.frame();
        }
    }

    fn finished(&self) -> usize {
        self.app.world.resource::<Finished>().0
    }

    fn for_each_animator(&mut self, mut change: impl FnMut(&mut SpriteAnimator)) {
        for &entity in &self.animated {
            let mut animator = self
                .app
                .world
                .get_component_mut::<SpriteAnimator>(entity)
                .expect("an animated sprite keeps its animator");
            change(&mut animator);
        }
    }

    /// Whether each animation plays, and the time and frame it is at.
    fn playheads(&self) -> Vec<(bool, f32, Option<usize>)> {
        self.animated
            .iter()
            .map(|&entity| {
                let animator = self
                    .app
                    .world
                    .get_component::<SpriteAnimator>(entity)
                    .expect("an animated sprite keeps its animator");
                (
                    animator.is_playing(),
                    animator.time(),
                    engine::animator_current_frame(&animator),
                )
            })
            .collect()
    }
}

fn playback_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("animation2d/sprites");
    criterion_parameterized_cases!(
        group,
        [
            ("animation2d.sprites.playing.100", 100_usize),
            ("animation2d.sprites.playing.5000", 5_000_usize),
        ],
        |b, &count: &usize| {
            let mut game = Game::new(count, 0);
            let before = game.playheads();
            b.iter(|| game.frames(FRAMES));
            for (before, after) in before.iter().zip(game.playheads()) {
                assert!(after.0, "an endless animation stopped");
                assert_ne!(before.2, after.2, "an animation shows the frame it started on");
            }
        },
    );
    criterion_parameterized_cases!(
        group,
        [
            ("animation2d.sprites.paused.100", 100_usize),
            ("animation2d.sprites.paused.5000", 5_000_usize),
        ],
        |b, &count: &usize| {
            let mut game = Game::new(count, 0);
            game.for_each_animator(SpriteAnimator::pause);
            game.frame();
            let before = game.playheads();
            b.iter(|| game.frames(FRAMES));
            assert!(before.iter().all(|playhead| !playhead.0));
            assert_eq!(before, game.playheads(), "a paused animation moved");
        },
    );
    criterion_parameterized_cases!(
        group,
        [
            ("animation2d.sprites.finished.100", 100_usize),
            ("animation2d.sprites.finished.5000", 5_000_usize),
        ],
        |b, &count: &usize| {
            let mut game = Game::new(count, 1);
            game.frames(60);
            assert_eq!(game.finished(), count, "every animation ends within a second");
            let before = game.playheads();
            b.iter(|| game.frames(FRAMES));
            assert!(before.iter().all(|playhead| !playhead.0));
            assert_eq!(before, game.playheads(), "a finished animation moved");
            assert_eq!(game.finished(), count, "an animation finished twice");
        },
    );
    group.finish();
}

fn change_cases(c: &mut Criterion<Instructions>) {
    const COUNT: usize = 1_000;
    let mut group = c.benchmark_group("animation2d/changes");
    criterion_case!(group, "animation2d.sprites.finish.1000", |b| {
        let mut game = Game::new(COUNT, 1);
        let end = CLIP_FRAMES as f32 * FRAME_SECS;
        game.for_each_animator(|animator| animator.seek(end - DT * 0.5).expect("a time in the clip"));
        // The game hears in the next frame of the ends of this one.
        b.iter(|| game.frames(2));
        assert_eq!(game.finished(), COUNT, "the game hears of every end");
        assert!(game.playheads().iter().all(|playhead| !playhead.0));
    });
    criterion_case!(group, "animation2d.sprites.play.1000", |b| {
        let mut game = Game::new(COUNT, 0);
        let run = clip(&game.sprites, 0);
        b.iter(|| {
            game.for_each_animator(|animator| engine::animator_play(animator, run.clone()));
            game.frame();
        });
        for &entity in &game.animated {
            let animator = game
                .app
                .world
                .get_component::<SpriteAnimator>(entity)
                .expect("an animated sprite keeps its animator");
            assert_eq!(engine::animator_animation(&animator).id(), run.id());
            assert_eq!(animator.time(), DT, "the clip starts over and moves one frame");
        }
    });
    criterion_case!(group, "animation2d.sprites.resolve.5000", |b| {
        let mut game = Game::new(5_000, 0);
        game.frames(FRAMES);
        let world = &game.app.world;
        let mut drawn = Vec::with_capacity(game.animated.len());
        b.iter(|| {
            drawn.clear();
            let registry = world.resource::<EffectiveSpriteRegistry>();
            drawn.extend(game.animated.iter().map(|&entity| {
                registry
                    .iter()
                    .find_map(|contributor| black_box(contributor.resolve(world, entity)))
            }));
        });
        for (sprite, playhead) in drawn.iter().zip(game.playheads()) {
            let shown = playhead.2.expect("the clip is loaded");
            let sprite = sprite.as_ref().expect("an animated sprite draws its clip");
            assert_eq!(sprite.id(), game.sprites[shown].id());
        }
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
    playback_cases(c);
    change_cases(c);
    assert_one_thread();
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);

//! Instruction counts for preparing world-space text on the CPU: one
//! `world_text_prepare_system` pass over a world of `TextRenderer` name plates
//! whose glyphs are all in the atlas. A still pass changes none of them; a
//! pass with a new text rewrites one plate before it.

use std::hint::black_box;
use std::time::Duration;

use acacia_benchmark_support::{Instructions, criterion_parameterized_cases};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_render::{TextRenderer, WorldTextDrawList, world_text_prepare_system};
use acacia_text::{FontSystem, GlyphAtlas};
use criterion::measurement::Measurement;
use criterion::{Criterion, criterion_main};

fn plate(index: usize, health: usize) -> String {
    format!("Guard {index:04} ({health}/100)")
}

fn plates(count: usize) -> (World, Vec<Entity>) {
    let mut world = World::new();
    world.register_component::<TextRenderer>("TextRenderer");
    world.insert_resource(FontSystem::new());
    world.insert_resource(GlyphAtlas::new());
    let entities = (0..count)
        .map(|index| {
            let entity = world.spawn();
            world.add_component(entity, TextRenderer::default().with_text(plate(index, 100)));
            entity
        })
        .collect();
    world_text_prepare_system(&mut world);
    (world, entities)
}

fn prepare_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("render/world-text");
    criterion_parameterized_cases!(
        group,
        [
            ("render.world-text.prepare.still.plates-100", (100, false)),
            ("render.world-text.prepare.still.plates-1000", (1000, false)),
            ("render.world-text.prepare.one-new-text.plates-1000", (1000, true)),
        ],
        |b, &(count, rewrite): &(usize, bool)| {
            let (mut world, entities) = plates(count);
            let mut health = 100;
            b.iter_custom(|iterations| {
                for _ in 0..iterations {
                    if rewrite {
                        health = if health == 10 { 99 } else { health - 1 };
                        world
                            .get_component_mut::<TextRenderer>(entities[0])
                            .expect("the plate keeps its text renderer")
                            .set_text(plate(0, health));
                    }
                    Instructions.start();
                    world_text_prepare_system(&mut world);
                    Instructions.end(());
                    let list = world.resource::<WorldTextDrawList>();
                    assert_eq!(list.entries.len(), count);
                    black_box(&list.instances);
                }
                Duration::ZERO
            });
        },
    );
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, prepare_cases);
criterion_main!(benches);

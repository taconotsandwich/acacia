use acacia_benchmark_support::criterion_case;
use acacia_ecs::Resource;
use acacia_ecs::world::World;
use criterion::Criterion;

/// A resource the size of a small per-frame scratch struct.
struct Scratch {
    values: [u64; 32],
}

impl Resource for Scratch {}

struct Other<const N: usize>;

impl<const N: usize> Resource for Other<N> {}

fn world_with_resources(sample_bias: u32) -> World {
    let mut world = World::new();
    world.insert_resource(Other::<0>);
    world.insert_resource(Other::<1>);
    world.insert_resource(Other::<2>);
    world.insert_resource(Other::<3>);
    world.insert_resource(Scratch {
        values: [u64::from(sample_bias); 32],
    });
    world.insert_resource(Other::<4>);
    world.insert_resource(Other::<5>);
    world.insert_resource(Other::<6>);
    world.insert_resource(Other::<7>);
    world
}

pub(crate) fn run(c: &mut Criterion<acacia_benchmark_support::Instructions>, sample_bias: u32) {
    // One lookup of a resource by its type, as `World::get_resource` and a
    // `Res` parameter both do.
    criterion_case!(c, "ecs.resource.get", |b| {
        let world = world_with_resources(sample_bias);
        b.iter(|| {
            world
                .get_resource::<Scratch>()
                .map(|scratch| std::hint::black_box(scratch.values[0]))
        });
    });
    // The two ways an exclusive system holds a resource next to the world:
    // taking it out and inserting it again, or a scope that leaves its box
    // where it is.
    criterion_case!(c, "ecs.resource.remove-insert", |b| {
        let mut world = world_with_resources(sample_bias);
        b.iter(|| {
            let mut scratch = world.remove_resource::<Scratch>().unwrap();
            scratch.values[0] += 1;
            std::hint::black_box(&mut world);
            world.insert_resource(scratch);
        });
    });
    criterion_case!(c, "ecs.resource.scope", |b| {
        let mut world = world_with_resources(sample_bias);
        b.iter(|| {
            world.resource_scope::<Scratch, _>(|world, mut scratch| {
                scratch.values[0] += 1;
                std::hint::black_box(world);
            })
        });
    });
}

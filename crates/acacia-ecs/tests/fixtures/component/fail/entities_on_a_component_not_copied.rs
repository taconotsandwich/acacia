use acacia_ecs::{Component, Entity};

#[derive(Component)]
#[component(clone = never)]
struct Lease {
    #[entities]
    holder: Entity,
}

fn main() {}

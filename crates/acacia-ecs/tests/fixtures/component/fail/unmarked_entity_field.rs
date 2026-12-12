use acacia_ecs::{Component, Entity};

#[derive(Clone, Component)]
struct Follow {
    target: Option<Entity>,
    distance: f32,
}

fn main() {}

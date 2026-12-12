use acacia_ecs::{Component, ComponentClone, Entity};

#[derive(Clone)]
struct Follow(Entity);

impl Component for Follow {
    const CLONE: ComponentClone<Self> = ComponentClone::copy_mapping_entities();

    fn name() -> &'static str {
        "Follow"
    }
}

fn main() {}

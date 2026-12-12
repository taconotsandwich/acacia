use acacia_ecs::{Component, ComponentClone, Entity, MapEntities};

#[derive(Clone, Component)]
struct Health(u32);

#[derive(Component)]
#[component(clone = skip)]
struct Cache {
    _owner: Entity,
}

#[derive(Component)]
#[component(clone = skip_entity)]
struct GeneratedChild(Entity);

#[derive(Component)]
#[component(clone = never)]
struct Lease(Option<Entity>);

#[derive(Clone, Copy)]
struct Bone {
    body: Entity,
}

impl MapEntities for Bone {
    fn map_entities(&mut self, map: &dyn Fn(Entity) -> Entity) {
        self.body.map_entities(map);
    }
}

#[derive(Clone, Component)]
struct Rig {
    #[entities]
    bones: Vec<Bone>,
    #[entities]
    anchor: Option<Entity>,
    stiffness: f32,
}

#[derive(Clone)]
struct HandLink(Entity);

impl Component for HandLink {
    const CLONE: ComponentClone<Self> = ComponentClone::copy_mapping_entities();

    fn name() -> &'static str {
        "HandLink"
    }
}

impl MapEntities for HandLink {
    fn map_entities(&mut self, map: &dyn Fn(Entity) -> Entity) {
        self.0.map_entities(map);
    }
}

fn main() {
    let _ = (
        Health::name(),
        Cache::name(),
        GeneratedChild::name(),
        Lease::name(),
        Rig::name(),
        HandLink::name(),
    );
}

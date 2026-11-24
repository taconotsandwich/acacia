use acacia_ecs::World;

pub struct PreparedDataAsset(Box<dyn FnOnce(&mut World)>);

impl PreparedDataAsset {
    pub fn new(apply: impl FnOnce(&mut World) + 'static) -> Self {
        Self(Box::new(apply))
    }
}

pub type PrepareHook = fn(&World, &str, &str, &[u8]) -> Result<Option<PreparedDataAsset>, String>;

static PREPARE: super::Registry<PrepareHook> = super::Registry::new();

pub fn register<Owner: 'static>(hook: PrepareHook) {
    PREPARE.register::<Owner>(hook);
}

pub(crate) fn prepare(
    world: &World,
    asset_id: &str,
    type_name: &str,
    payload: &[u8],
) -> Result<Vec<PreparedDataAsset>, String> {
    PREPARE
        .callbacks()
        .into_iter()
        .map(|hook| hook(world, asset_id, type_name, payload))
        .filter_map(Result::transpose)
        .collect()
}

pub(crate) fn apply(world: &mut World, prepared: Vec<PreparedDataAsset>) {
    for value in prepared {
        (value.0)(world);
    }
}

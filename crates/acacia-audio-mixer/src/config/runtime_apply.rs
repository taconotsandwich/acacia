use super::AudioConfig;
use acacia_ecs::World;
use std::sync::OnceLock;

type Apply = fn(&mut World, &AudioConfig);
static DEVICE: OnceLock<Apply> = OnceLock::new();
static EVENT: OnceLock<Apply> = OnceLock::new();

pub fn register(apply: Apply) {
    let _ = DEVICE.set(apply);
}
pub fn register_event(apply: Apply) {
    let _ = EVENT.set(apply);
}
pub(super) fn apply(world: &mut World, config: &AudioConfig) {
    if let Some(apply) = DEVICE.get() {
        apply(world, config);
    }
    if let Some(apply) = EVENT.get() {
        apply(world, config);
    }
}

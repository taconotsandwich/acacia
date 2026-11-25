use std::any::TypeId;
use std::sync::RwLock;

use acacia_ecs::World;
use acacia_render::PipelineConfig;

/// A package-specific mutation that completes an already-validated pipeline replacement.
pub type PipelineApply = Box<dyn FnOnce(&mut World)>;

/// Validate and prepare one package-specific portion of a pipeline replacement.
pub type PipelinePrepareHook = fn(&PipelineConfig) -> Result<PipelineApply, String>;

static PREPARE_HOOKS: RwLock<Vec<(TypeId, PipelinePrepareHook)>> = RwLock::new(Vec::new());

/// Register the package-specific work a render pipeline replacement needs.
pub fn register_pipeline_prepare_hook<Owner: 'static>(hook: PipelinePrepareHook) {
    let mut hooks = PREPARE_HOOKS
        .write()
        .expect("render pipeline hook registry poisoned");
    let owner = TypeId::of::<Owner>();
    if hooks.iter().all(|(registered, _)| *registered != owner) {
        hooks.push((owner, hook));
    }
}

pub(crate) fn prepare_pipeline_applies(
    config: &PipelineConfig,
) -> Result<Vec<PipelineApply>, String> {
    let hooks = PREPARE_HOOKS
        .read()
        .expect("render pipeline hook registry poisoned")
        .iter()
        .map(|(_, hook)| *hook)
        .collect::<Vec<_>>();
    hooks.into_iter().map(|hook| hook(config)).collect()
}

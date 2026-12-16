use std::any::TypeId;
use std::fmt;
use std::sync::RwLock;

use acacia_ecs::World;
use acacia_render::AcaciaRendererConfig;

/// A package-specific mutation that completes an already-validated pipeline replacement.
pub type PipelineApply = Box<dyn FnOnce(&mut World)>;

/// Failure returned by a [`PipelinePrepareHook`] when validating or preparing a
/// package-specific portion of a pipeline replacement.
#[derive(Debug)]
pub enum PipelinePrepareError {
    /// A pipeline feature setting failed validation.
    InvalidSetting(String),
    /// A package prepare hook failed with an underlying typed error.
    Hook {
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

impl fmt::Display for PipelinePrepareError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidSetting(message) => f.write_str(message),
            Self::Hook { source } => write!(f, "{source}"),
        }
    }
}

impl std::error::Error for PipelinePrepareError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidSetting(_) => None,
            Self::Hook { source } => Some(source.as_ref()),
        }
    }
}

/// Validate and prepare one package-specific portion of a pipeline replacement.
pub type PipelinePrepareHook = fn(&AcaciaRendererConfig) -> Result<PipelineApply, PipelinePrepareError>;

static PREPARE_HOOKS: RwLock<Vec<(TypeId, PipelinePrepareHook)>> = RwLock::new(Vec::new());

/// Register the package-specific work a render pipeline replacement needs.
pub fn register_pipeline_prepare_hook<Owner: 'static>(hook: PipelinePrepareHook) {
    let mut hooks = PREPARE_HOOKS.write().expect("render pipeline hook registry poisoned");
    let owner = TypeId::of::<Owner>();
    if hooks.iter().all(|(registered, _)| *registered != owner) {
        hooks.push((owner, hook));
    }
}

pub(crate) fn prepare_pipeline_applies(
    config: &AcaciaRendererConfig,
) -> Result<Vec<PipelineApply>, PipelinePrepareError> {
    let hooks = PREPARE_HOOKS
        .read()
        .expect("render pipeline hook registry poisoned")
        .iter()
        .map(|(_, hook)| *hook)
        .collect::<Vec<_>>();
    hooks.into_iter().map(|hook| hook(config)).collect()
}

use std::sync::Arc;

use acacia_ecs::world::World;
use hashbrown::HashMap;

use crate::{
    clip::{ClipCallback, NativeCallback},
    error::TweenError,
    target::{TargetBinding, TweenTarget, TweenType},
    value::TweenValueKind,
};

#[derive(Clone)]
pub(crate) enum ResolvedCallback {
    Native(NativeCallback),
    #[cfg(feature = "script-bridge")]
    Managed(u64),
}

#[derive(Clone, Default)]
pub struct TweenBindings {
    pub(crate) targets: HashMap<Arc<str>, (TweenValueKind, TargetBinding)>,
    pub(crate) callbacks: HashMap<Arc<str>, ResolvedCallback>,
}

impl TweenBindings {
    pub fn new() -> Self {
        Self::default()
    }

    /// Shared by plays that bind nothing, so they need not build maps to say so.
    pub(crate) fn empty() -> &'static Self {
        static EMPTY: std::sync::OnceLock<TweenBindings> = std::sync::OnceLock::new();
        EMPTY.get_or_init(Self::default)
    }

    pub fn bind_target<T: TweenType>(
        &mut self,
        name: impl Into<Arc<str>>,
        target: TweenTarget<T>,
    ) -> Result<&mut Self, TweenError> {
        let name = name.into();
        if name.trim().is_empty() || !target.binding.is_concrete() {
            return Err(TweenError::MissingBinding);
        }
        self.targets.insert(name, (T::KIND, target.binding));
        Ok(self)
    }

    pub fn bind_callback(
        &mut self,
        name: impl Into<Arc<str>>,
        callback: impl Fn(&mut World) + Send + Sync + 'static,
    ) -> Result<&mut Self, TweenError> {
        let name = name.into();
        if name.trim().is_empty() {
            return Err(TweenError::MissingBinding);
        }
        self.callbacks
            .insert(name, ResolvedCallback::Native(Arc::new(callback)));
        Ok(self)
    }

    pub(crate) fn target(
        &self,
        target: &TargetBinding,
        kind: TweenValueKind,
    ) -> Result<TargetBinding, TweenError> {
        match target {
            TargetBinding::Channels {
                source,
                source_kind,
                mask,
            } => Ok(TargetBinding::Channels {
                source: Arc::new(self.target(source, *source_kind)?),
                source_kind: *source_kind,
                mask: *mask,
            }),
            TargetBinding::Named(name) => {
                let (bound_kind, binding) =
                    self.targets.get(name).ok_or(TweenError::MissingBinding)?;
                if *bound_kind != kind {
                    return Err(TweenError::TypeMismatch);
                }
                Ok(binding.clone())
            }
            binding => Ok(binding.clone()),
        }
    }

    pub(crate) fn callback(&self, callback: &ClipCallback) -> Result<ResolvedCallback, TweenError> {
        match callback {
            ClipCallback::Native(callback) => Ok(ResolvedCallback::Native(callback.clone())),
            #[cfg(feature = "script-bridge")]
            ClipCallback::Managed(id) => Ok(ResolvedCallback::Managed(*id)),
            ClipCallback::Named(name) => self
                .callbacks
                .get(name)
                .cloned()
                .ok_or(TweenError::MissingBinding),
        }
    }
}

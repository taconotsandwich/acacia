//! The inspection providers a host adds to a backend, lent to each session's registry.

use std::sync::{Arc, Mutex, MutexGuard};

use acacia_app::App;
use acacia_ecs::World;
use acacia_inspection::{InspectionProvider, InspectionProviderError, InspectionRecord, InspectionRegistry};

/// A host's provider, shared by the registries of the sessions that follow one another.
///
/// A registry owns its providers and a session's registry is dropped with the
/// session, so the host's provider is held here and each registry gets a handle.
#[derive(Clone)]
pub(super) struct HostProvider {
    domain: String,
    provider: Arc<Mutex<Box<dyn InspectionProvider>>>,
}

impl HostProvider {
    pub(super) fn new(provider: impl InspectionProvider + 'static) -> Self {
        Self {
            domain: provider.domain().to_owned(),
            provider: Arc::new(Mutex::new(Box::new(provider))),
        }
    }

    fn provider(&self) -> MutexGuard<'_, Box<dyn InspectionProvider>> {
        self.provider.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl InspectionProvider for HostProvider {
    fn domain(&self) -> &str {
        &self.domain
    }

    fn prepare(&self, app: &mut App) {
        self.provider().prepare(app);
    }

    fn capture(&self, world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        self.provider().capture(world, query)
    }

    fn command(&self, world: &mut World, command: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        self.provider().command(world, command)
    }
}

/// The registry of one session: the host's providers, then those the session's
/// own plugins registered in `world`. A domain served by both is served by the
/// one registered last, as everywhere else a domain is registered twice.
pub(super) fn session_registry(host: &[HostProvider], world: &World) -> InspectionRegistry {
    let mut registry = InspectionRegistry::new();
    for provider in host {
        registry.register(provider.clone());
    }
    registry.extend_from_world(world);
    registry
}

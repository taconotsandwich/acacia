//! Registration and lookup for domain [`InspectionProvider`]s.

use acacia_app::App;
use acacia_ecs::World;

use crate::{
    InspectionProvider, InspectionReply, InspectionRequest, InspectionSnapshot, InspectionUnavailable, PlaySessionId,
};

/// A runtime package's factory for one domain's inspection provider.
#[derive(Clone, Copy)]
pub struct InspectionProviderFactory(pub fn() -> Box<dyn InspectionProvider>);

/// Every inspection provider factory linked into the current executable.
#[cfg(not(target_arch = "wasm32"))]
#[linkme::distributed_slice]
pub static LINKED_INSPECTION_PROVIDERS: [InspectionProviderFactory];

/// Empty fallback on `wasm32` targets where linker sections are unsupported;
/// plugins register providers at initialization via [`register_linked_provider`].
#[cfg(target_arch = "wasm32")]
pub static LINKED_INSPECTION_PROVIDERS: [InspectionProviderFactory; 0] = [];

#[cfg(target_arch = "wasm32")]
static RUNTIME_INSPECTION_PROVIDERS: std::sync::Mutex<Vec<InspectionProviderFactory>> =
    std::sync::Mutex::new(Vec::new());

/// Register an [`InspectionProviderFactory`] at runtime for targets without
/// linker-section distributed slices (such as `wasm32`). Safe to call repeatedly
/// across plugins or tests; duplicate domains overwrite deterministically when
/// [`InspectionRegistry::from_linked`] sorts and inserts them.
pub fn register_linked_provider(factory: InspectionProviderFactory) {
    #[cfg(target_arch = "wasm32")]
    {
        RUNTIME_INSPECTION_PROVIDERS
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .push(factory);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = factory;
}

/// The set of domain [`InspectionProvider`]s serving a running session.
#[derive(Default)]
pub struct InspectionRegistry {
    providers: Vec<Box<dyn InspectionProvider>>,
}

impl std::fmt::Debug for InspectionRegistry {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InspectionRegistry")
            .field("domains", &self.domains())
            .finish()
    }
}

impl InspectionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Build a registry populated with every factory in [`LINKED_INSPECTION_PROVIDERS`].
    pub fn from_linked() -> Self {
        let mut registry = Self::new();
        registry.extend_linked();
        registry
    }

    /// Register a concrete provider, replacing any existing provider for the same domain.
    pub fn register(&mut self, provider: impl InspectionProvider + 'static) {
        self.register_boxed(Box::new(provider));
    }

    /// Register a boxed provider, replacing any existing provider for the same domain.
    pub fn register_boxed(&mut self, provider: Box<dyn InspectionProvider>) {
        if let Some(slot) = self
            .providers
            .iter_mut()
            .find(|existing| existing.domain() == provider.domain())
        {
            *slot = provider;
            return;
        }
        self.providers.push(provider);
    }

    /// Instantiate and register a provider from `factory`.
    pub fn register_factory(&mut self, factory: InspectionProviderFactory) {
        self.register_boxed((factory.0)());
    }

    /// Instantiate and register every factory in [`LINKED_INSPECTION_PROVIDERS`],
    /// sorted deterministically by domain name.
    pub fn extend_linked(&mut self) {
        let mut linked: Vec<_> = LINKED_INSPECTION_PROVIDERS
            .iter()
            .map(|factory| (factory.0)())
            .collect();
        #[cfg(target_arch = "wasm32")]
        {
            let guard = RUNTIME_INSPECTION_PROVIDERS
                .lock()
                .unwrap_or_else(|err| err.into_inner());
            linked.extend(guard.iter().map(|factory| (factory.0)()));
        }
        linked.sort_by(|left, right| left.domain().cmp(right.domain()));
        for provider in linked {
            self.register_boxed(provider);
        }
    }

    /// Prepare every registered provider on `app` before a session begins ticking.
    pub fn prepare(&self, app: &mut App) {
        for provider in &self.providers {
            provider.prepare(app);
        }
    }

    pub fn provider(&self, domain: &str) -> Option<&dyn InspectionProvider> {
        self.providers
            .iter()
            .find(|provider| provider.domain() == domain)
            .map(|provider| &**provider)
    }

    pub fn domains(&self) -> Vec<&str> {
        self.providers.iter().map(|provider| provider.domain()).collect()
    }

    pub fn len(&self) -> usize {
        self.providers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.providers.is_empty()
    }

    /// Answer a read-only capture request against `world` for `running` at `frame`.
    pub fn answer_capture(
        &self,
        running: Option<PlaySessionId>,
        frame: u64,
        request: InspectionRequest,
        world: &World,
    ) -> InspectionReply {
        let (provider, session, domain, query) = self.resolve_request(running, request)?;
        match provider.capture(world, &query) {
            Ok(records) => Ok(InspectionSnapshot {
                session,
                domain,
                frame,
                records,
            }),
            Err(detail) => Err(InspectionUnavailable::ProviderFailed { domain, detail }),
        }
    }

    /// Answer a mutating command request against `world` for `running` at `frame`.
    pub fn answer_command(
        &self,
        running: Option<PlaySessionId>,
        frame: u64,
        request: InspectionRequest,
        world: &mut World,
    ) -> InspectionReply {
        let (provider, session, domain, query) = self.resolve_request(running, request)?;
        match provider.command(world, &query) {
            Ok(records) => Ok(InspectionSnapshot {
                session,
                domain,
                frame,
                records,
            }),
            Err(detail) => Err(InspectionUnavailable::ProviderFailed { domain, detail }),
        }
    }

    fn resolve_request(
        &self,
        running: Option<PlaySessionId>,
        request: InspectionRequest,
    ) -> Result<(&dyn InspectionProvider, PlaySessionId, String, Vec<u8>), InspectionUnavailable> {
        let session = running.ok_or(InspectionUnavailable::NoSession)?;
        if request.session != session {
            return Err(InspectionUnavailable::StaleSession {
                requested: request.session,
                answered_by: session,
            });
        }
        let InspectionRequest { domain, query, .. } = request;
        let Some(provider) = self.provider(&domain) else {
            return Err(InspectionUnavailable::UnknownDomain { domain });
        };
        Ok((provider, session, domain, query))
    }
}

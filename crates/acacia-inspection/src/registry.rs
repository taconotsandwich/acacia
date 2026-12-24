//! Registration and lookup for domain [`InspectionProvider`]s.

use acacia_app::App;
use acacia_ecs::{Resource, World};

use crate::{
    InspectionProvider, InspectionReply, InspectionRequest, InspectionSnapshot, InspectionUnavailable, PlaySessionId,
};

/// A runtime package's factory for one domain's inspection provider.
#[derive(Clone, Copy)]
pub struct InspectionProviderFactory(pub fn() -> Box<dyn InspectionProvider>);

/// The provider factories that the plugins built into a [`World`] registered.
///
/// A plugin whose crate serves an inspection domain adds its factory with
/// [`register_provider`] in `build`; session owners read the set back with
/// [`InspectionRegistry::from_world`].
#[derive(Default)]
pub struct InspectionProviders {
    factories: Vec<InspectionProviderFactory>,
}

impl Resource for InspectionProviders {}

/// Register `factory` among the inspection providers of `world`.
///
/// Call it from a plugin's `build` on every target. A provider whose domain is
/// registered twice is served by the factory registered last.
pub fn register_provider(world: &mut World, factory: InspectionProviderFactory) {
    if let Some(mut providers) = world.get_resource_mut::<InspectionProviders>() {
        providers.factories.push(factory);
        return;
    }
    world.insert_resource(InspectionProviders {
        factories: vec![factory],
    });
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

    /// Build a registry holding a provider for every factory registered in `world`.
    pub fn from_world(world: &World) -> Self {
        let mut registry = Self::new();
        registry.extend_from_world(world);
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

    /// Instantiate and register every factory registered in `world`, sorted by
    /// domain name. Of two factories for one domain, the one registered last
    /// serves it.
    pub fn extend_from_world(&mut self, world: &World) {
        let Some(providers) = world.get_resource::<InspectionProviders>() else {
            return;
        };
        let mut instantiated: Vec<_> = providers.factories.iter().map(|factory| (factory.0)()).collect();
        drop(providers);
        instantiated.sort_by(|left, right| left.domain().cmp(right.domain()));
        for provider in instantiated {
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
            Err(error) => Err(InspectionUnavailable::ProviderFailed {
                domain,
                detail: error.to_string(),
            }),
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
            Err(error) => Err(InspectionUnavailable::ProviderFailed {
                domain,
                detail: error.to_string(),
            }),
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

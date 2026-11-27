//! State an engine package keeps in the session, one value per type.

use std::any::{Any, TypeId};
use std::collections::BTreeMap;
use std::fmt::Debug;

use super::EditorSession;

/// State a package keeps in the session for the open project. Opening or
/// replacing a project drops it.
pub trait SessionDomain: Any + Debug + Send {
    /// Project the current session state, including builds that reuse file facts.
    fn project(&self, _session: &EditorSession, _snapshot: &mut crate::state::EditorPanelSnapshot) {
    }

    /// Reset project state and retain session-scoped services when true.
    fn reset_project(&mut self) -> bool {
        false
    }
}

#[derive(Debug, Default)]
pub(super) struct SessionDomains(BTreeMap<TypeId, Box<dyn SessionDomain>>);

impl SessionDomains {
    pub(super) fn project(
        &self,
        session: &EditorSession,
        snapshot: &mut crate::state::EditorPanelSnapshot,
    ) {
        for domain in self.0.values() {
            domain.project(session, snapshot);
        }
    }

    pub(super) fn clear(&mut self) {
        self.0.retain(|_, domain| domain.reset_project());
    }
}

impl EditorSession {
    /// The package state of type `T`, once the package has kept some.
    pub fn domain<T: SessionDomain>(&self) -> Option<&T> {
        let domain: &dyn Any = self.domains.0.get(&TypeId::of::<T>())?.as_ref();
        domain.downcast_ref()
    }

    /// The package state of type `T`, made from its default on first use.
    pub fn domain_mut<T: SessionDomain + Default>(&mut self) -> &mut T {
        let domain: &mut dyn Any = self
            .domains
            .0
            .entry(TypeId::of::<T>())
            .or_insert_with(|| Box::new(T::default()))
            .as_mut();
        domain
            .downcast_mut()
            .expect("domains are keyed by their type")
    }
}

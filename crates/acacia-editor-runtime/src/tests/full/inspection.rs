//! Inspecting the running world through a registered provider: a request reaches
//! the domain it names, and only for the session it names.

use acacia_ecs::World;
use acacia_editor_play::backend_contract::{minimal_node, minimal_world};
use acacia_editor_play::{
    InspectionIdentity, InspectionRecord, InspectionRequest, InspectionUnavailable, PlaySessionId,
};

use super::*;

const DOMAIN: &str = "fixture";
const QUERY_REFUSE: &[u8] = b"refuse";

/// A small domain that reports the root node, and counts what reaches it.
struct Fixture {
    domain: &'static str,
    captures: Arc<AtomicUsize>,
}

impl InspectionProvider for Fixture {
    fn domain(&self) -> &str {
        self.domain
    }

    fn capture(&self, world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, String> {
        self.captures.fetch_add(1, Ordering::SeqCst);
        if query == QUERY_REFUSE {
            return Err("refused".to_owned());
        }
        let entity = world
            .lookup_by_id(minimal_node().id)
            .ok_or("the root node must be in the running world")?;
        Ok(vec![InspectionRecord {
            identity: InspectionIdentity {
                entity: world.get_entity_id(entity).ok_or("an entity without id")?,
                graph_revision: None,
                execution: None,
                source_node: None,
            },
            payload: query.to_vec(),
        }])
    }
}

fn inspectable() -> (RuntimePlayBackend, Arc<AtomicUsize>) {
    let captures = Arc::new(AtomicUsize::new(0));
    let backend = RuntimePlayBackend::new().with_inspection_provider(Fixture {
        domain: DOMAIN,
        captures: Arc::clone(&captures),
    });
    (backend, captures)
}

fn enter(backend: &mut RuntimePlayBackend) -> PlaySessionId {
    backend.enter(&minimal_world(), Path::new(".")).unwrap();
    backend
        .inspection_session()
        .expect("an entered backend must report its session")
}

fn asking(session: PlaySessionId, query: &[u8]) -> InspectionRequest {
    InspectionRequest {
        session,
        domain: DOMAIN.to_owned(),
        query: query.to_vec(),
    }
}

#[test]
fn every_enter_begins_a_session_of_its_own() {
    let (mut backend, _) = inspectable();
    assert_eq!(backend.inspection_session(), None);

    let first = enter(&mut backend);
    assert_eq!(backend.inspection_session(), Some(first));
    backend.exit().unwrap();
    assert_eq!(backend.inspection_session(), None);

    assert_ne!(enter(&mut backend), first);
    backend.exit().unwrap();
}

#[test]
fn a_snapshot_says_which_session_and_frame_it_was_captured_at() {
    let (mut backend, _) = inspectable();
    let session = enter(&mut backend);
    let stepped = backend.step(3).unwrap();

    let snapshot = backend.inspect(asking(session, b"query")).unwrap();

    assert_eq!(snapshot.session, session);
    assert_eq!(snapshot.domain, DOMAIN);
    assert_eq!(snapshot.frame, stepped.frame);
    assert_eq!(snapshot.records.len(), 1);
    assert_eq!(snapshot.records[0].identity.entity, minimal_node().id);
    assert_eq!(snapshot.records[0].payload, b"query");
    backend.exit().unwrap();
}

#[test]
fn a_request_for_another_session_does_not_reach_the_provider() {
    let (mut backend, captures) = inspectable();
    let earlier = enter(&mut backend);
    backend.exit().unwrap();
    assert_eq!(
        backend.inspect(asking(earlier, b"query")),
        Err(InspectionUnavailable::NoSession)
    );

    let running = enter(&mut backend);
    assert_eq!(
        backend.inspect(asking(earlier, b"query")),
        Err(InspectionUnavailable::StaleSession {
            requested: earlier,
            answered_by: running,
        })
    );
    assert_eq!(captures.load(Ordering::SeqCst), 0);
    backend.exit().unwrap();
}

#[test]
fn a_request_reaches_only_the_domain_it_names() {
    let (backend, captures) = inspectable();
    let others = Arc::new(AtomicUsize::new(0));
    let mut backend = backend.with_inspection_provider(Fixture {
        domain: "another",
        captures: Arc::clone(&others),
    });
    let session = enter(&mut backend);

    backend.inspect(asking(session, b"query")).unwrap();

    assert_eq!(captures.load(Ordering::SeqCst), 1);
    assert_eq!(others.load(Ordering::SeqCst), 0);
    backend.exit().unwrap();
}

#[test]
fn a_domain_that_cannot_answer_says_why() {
    let (mut backend, captures) = inspectable();
    let session = enter(&mut backend);

    assert_eq!(
        backend.inspect(InspectionRequest {
            session,
            domain: "nobody".to_owned(),
            query: Vec::new(),
        }),
        Err(InspectionUnavailable::UnknownDomain {
            domain: "nobody".to_owned(),
        })
    );
    assert_eq!(captures.load(Ordering::SeqCst), 0);
    assert_eq!(
        backend.inspect(asking(session, QUERY_REFUSE)),
        Err(InspectionUnavailable::ProviderFailed {
            domain: DOMAIN.to_owned(),
            detail: "refused".to_owned(),
        })
    );
    backend.exit().unwrap();
}

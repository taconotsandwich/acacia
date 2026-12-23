//! Inspecting the running world through a registered provider: a request reaches
//! the domain it names, and only for the session it names.

use acacia_ecs::World;
use acacia_editor_play::backend_contract::{minimal_node, minimal_world};
use acacia_inspection::{
    InspectionIdentity, InspectionProvider, InspectionProviderFactory, InspectionRecord, InspectionRequest,
    InspectionUnavailable, PlaySessionId, register_provider,
};

use super::*;
use crate::session_extension::PlaySessionExtension;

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

    fn capture(
        &self,
        world: &World,
        query: &[u8],
    ) -> Result<Vec<InspectionRecord>, acacia_inspection::InspectionProviderError> {
        use acacia_inspection::InspectionProviderError;
        self.captures.fetch_add(1, Ordering::SeqCst);
        if query == QUERY_REFUSE {
            return Err(InspectionProviderError::Domain("refused".into()));
        }
        let entity = world.lookup_by_id(minimal_node().id).ok_or_else(|| {
            InspectionProviderError::MissingState("the root node must be in the running world".to_owned())
        })?;
        Ok(vec![InspectionRecord {
            identity: InspectionIdentity {
                entity: world
                    .get_entity_id(entity)
                    .ok_or_else(|| InspectionProviderError::MissingState("an entity without id".to_owned()))?,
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
    let backend = RuntimePlayBackend::new(&[]).with_inspection_provider(Fixture {
        domain: DOMAIN,
        captures: Arc::clone(&captures),
    });
    (backend, captures)
}

fn enter(backend: &mut RuntimePlayBackend) -> PlaySessionId {
    let project = no_package_project();
    backend
        .enter(PlaySessionStart::new(&minimal_world(), project.path()))
        .unwrap();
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

/// A domain the session's own plugins register, the way a package's plugin
/// registers its provider in the world it builds.
struct Registered;

impl InspectionProvider for Registered {
    fn domain(&self) -> &str {
        REGISTERED_DOMAIN
    }

    fn capture(
        &self,
        _world: &World,
        _query: &[u8],
    ) -> Result<Vec<InspectionRecord>, acacia_inspection::InspectionProviderError> {
        Ok(Vec::new())
    }

    fn command(
        &self,
        world: &mut World,
        command: &[u8],
    ) -> Result<Vec<InspectionRecord>, acacia_inspection::InspectionProviderError> {
        let entity = world.lookup_by_id(minimal_node().id).ok_or_else(|| {
            acacia_inspection::InspectionProviderError::MissingState(
                "the root node must be in the running world".to_owned(),
            )
        })?;
        world.despawn(entity);
        Ok(vec![InspectionRecord {
            identity: InspectionIdentity {
                entity: minimal_node().id,
                graph_revision: None,
                execution: None,
                source_node: None,
            },
            payload: command.to_vec(),
        }])
    }
}

const REGISTERED_DOMAIN: &str = "registered fixture";

struct RegisteringPackage;

const REGISTERING_PACKAGE: &'static dyn PlaySessionExtension = &RegisteringPackage;

thread_local! {
    /// Whether the package registers its provider in the next session it is installed into.
    static REGISTERS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    static TEXT_INPUT: std::cell::Cell<Option<acacia_editor_play::PlayTextInput>> =
        const { std::cell::Cell::new(None) };
}

impl PlaySessionExtension for RegisteringPackage {
    fn install(&self, app: &mut acacia_app::App, _scripts: bool) {
        if REGISTERS.with(std::cell::Cell::get) {
            register_provider(&mut app.world, InspectionProviderFactory(|| Box::new(Registered)));
        }
    }

    fn text_input(&self, _session: &crate::session::PlaySession) -> Option<acacia_editor_play::PlayTextInput> {
        TEXT_INPUT.with(std::cell::Cell::get)
    }
}

pub(super) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(REGISTERING_PACKAGE);
}

fn asking_registered(session: PlaySessionId, command: &[u8]) -> InspectionRequest {
    InspectionRequest {
        session,
        domain: REGISTERED_DOMAIN.to_owned(),
        query: command.to_vec(),
    }
}

#[test]
fn a_session_serves_the_domains_its_own_plugins_register() {
    let mut backend = RuntimePlayBackend::new(&[]);
    let session = enter(&mut backend);
    assert_eq!(
        backend
            .inspect(asking_registered(session, b""))
            .expect("the registered domain must answer")
            .domain,
        REGISTERED_DOMAIN
    );
    backend.exit().unwrap();
}

#[test]
fn a_later_session_does_not_serve_a_domain_only_an_earlier_one_registered() {
    let mut backend = RuntimePlayBackend::new(&[]);
    let first = enter(&mut backend);
    backend
        .inspect(asking_registered(first, b""))
        .expect("the first session registers the domain");
    backend.exit().unwrap();

    REGISTERS.with(|registers| registers.set(false));
    let second = enter(&mut backend);
    assert_eq!(
        backend.inspect(asking_registered(second, b"")),
        Err(InspectionUnavailable::UnknownDomain {
            domain: REGISTERED_DOMAIN.to_owned(),
        })
    );
    backend.exit().unwrap();
}

#[test]
fn a_domain_both_the_host_and_the_session_register_is_served_by_the_one_registered_last() {
    let captures = Arc::new(AtomicUsize::new(0));
    let mut backend = RuntimePlayBackend::new(&[]).with_inspection_provider(Fixture {
        domain: REGISTERED_DOMAIN,
        captures: Arc::clone(&captures),
    });
    let session = enter(&mut backend);

    let reply = backend.inspect(asking_registered(session, b"")).unwrap();

    assert!(
        reply.records.is_empty(),
        "the session's provider, registered after the host's, must serve the domain"
    );
    assert_eq!(captures.load(Ordering::SeqCst), 0);
    backend.exit().unwrap();
}

#[test]
fn every_session_serves_the_profiler_domain() {
    let mut backend = RuntimePlayBackend::new(&[]);
    let session = enter(&mut backend);
    let reply = backend
        .inspect(InspectionRequest {
            session,
            domain: acacia_inspection::profiler_provider::PROFILER_INSPECTION_DOMAIN.to_owned(),
            query: Vec::new(),
        })
        .expect("the profiler domain must answer");
    assert_eq!(reply.records.len(), 1);
    backend.exit().unwrap();
}

#[test]
fn a_host_provider_is_served_beside_the_domains_the_session_registers() {
    let (mut backend, _) = inspectable();
    let session = enter(&mut backend);
    backend
        .inspect(asking(session, b""))
        .expect("the host's domain must answer");
    backend
        .inspect(asking_registered(session, b""))
        .expect("the session's domain must answer");
    backend.exit().unwrap();
}

#[test]
fn a_command_changes_the_running_world_and_reports_it() {
    let mut backend = RuntimePlayBackend::new(&[]);
    let session = enter(&mut backend);

    let answer = backend
        .inspection_command(asking_registered(session, b"remove"))
        .expect("the registered domain takes commands");

    assert_eq!(answer.session, session);
    assert_eq!(answer.records[0].payload, b"remove");
    let again = backend.inspection_command(asking_registered(session, b"remove"));
    assert!(
        matches!(again, Err(InspectionUnavailable::ProviderFailed { .. })),
        "the first command must have removed the node, got {again:?}"
    );
    backend.exit().unwrap();
}

#[test]
fn a_command_for_another_session_does_not_reach_the_provider() {
    let mut backend = RuntimePlayBackend::new(&[]);
    let earlier = enter(&mut backend);
    backend.exit().unwrap();
    assert_eq!(
        backend.inspection_command(asking_registered(earlier, b"remove")),
        Err(InspectionUnavailable::NoSession)
    );

    let running = enter(&mut backend);
    assert_eq!(
        backend.inspection_command(asking_registered(earlier, b"remove")),
        Err(InspectionUnavailable::StaleSession {
            requested: earlier,
            answered_by: running,
        })
    );
    backend
        .inspection_command(asking_registered(running, b"remove"))
        .expect("the node must still be there for the running session");
    backend.exit().unwrap();
}

#[test]
fn a_domain_takes_no_commands_unless_it_says_so() {
    let (mut backend, _) = inspectable();
    let session = enter(&mut backend);

    assert_eq!(
        backend.inspection_command(asking(session, b"anything")),
        Err(InspectionUnavailable::ProviderFailed {
            domain: DOMAIN.to_owned(),
            detail: format!("the {DOMAIN} domain takes no commands"),
        })
    );
    backend.exit().unwrap();
}

#[test]
fn registered_extension_text_input_overrides_default() {
    struct ResetTextInput;
    impl Drop for ResetTextInput {
        fn drop(&mut self) {
            TEXT_INPUT.with(|cell| cell.set(None));
        }
    }

    let expected = acacia_editor_play::PlayTextInput {
        enabled: true,
        candidate_area: Some([0.1, 0.2, 0.3, 0.05]),
    };
    TEXT_INPUT.with(|cell| cell.set(Some(expected)));
    let _reset = ResetTextInput;

    let mut backend = RuntimePlayBackend::new(&[]);
    let _session = enter(&mut backend);
    assert_eq!(backend.text_input(), expected);
    backend.exit().unwrap();
}

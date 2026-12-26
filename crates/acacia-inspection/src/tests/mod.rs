use std::sync::{Arc, Mutex};

use acacia_app::App;
use acacia_binary::typed_payload;
use acacia_core::playback::{PLAYBACK_HISTORY_PAYLOAD, PlaybackHistory, PlaybackHistoryEntry};
use acacia_ecs::World;
use uuid::Uuid;

use crate::{
    GraphRevision, InspectionIdentity, InspectionProvider, InspectionProviderError, InspectionProviderFactory,
    InspectionRecord, InspectionRegistry, InspectionReply, InspectionRequest, InspectionSnapshot, InspectionTransport,
    InspectionUnavailable, PlaySessionId, capture_scoped, command_scoped, history_record, identity, register_provider,
};

const OPAQUE: [u8; 3] = [0xff, b'\n', 0x00];
const FIXTURE_DOMAIN: &str = "fixture.inspection";
const REGISTERED_TEST_DOMAIN: &str = "fixture.registered";

#[derive(Default)]
struct State {
    captures: usize,
    prepared: bool,
    entity: Option<Uuid>,
}

struct FixtureProvider {
    domain: &'static str,
    state: Arc<Mutex<State>>,
}

impl InspectionProvider for FixtureProvider {
    fn domain(&self) -> &str {
        self.domain
    }

    fn prepare(&self, app: &mut App) {
        self.state.lock().unwrap().prepared = true;
        let entity = app.world.spawn();
        let id = Uuid::from_u128(0xdead_beef);
        app.world.assign_specific_id(entity, id);
        self.state.lock().unwrap().entity = Some(id);
    }

    fn capture(&self, world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        let mut state = self.state.lock().unwrap();
        state.captures += 1;
        if query == b"fail" {
            return Err(InspectionProviderError::Domain("refused".into()));
        }
        let entity_id = state
            .entity
            .ok_or_else(|| InspectionProviderError::MissingState("not prepared".to_owned()))?;
        let _entity = world
            .lookup_by_id(entity_id)
            .ok_or_else(|| InspectionProviderError::MissingState("missing entity".to_owned()))?;
        Ok(vec![InspectionRecord {
            identity: identity(entity_id, None),
            payload: query.to_vec(),
        }])
    }

    fn command(&self, world: &mut World, command: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        let entity_id = self
            .state
            .lock()
            .unwrap()
            .entity
            .ok_or_else(|| InspectionProviderError::MissingState("not prepared".to_owned()))?;
        if command == b"despawn" {
            let entity = world
                .lookup_by_id(entity_id)
                .ok_or_else(|| InspectionProviderError::MissingState("already gone".to_owned()))?;
            world.despawn(entity);
            return Ok(vec![InspectionRecord {
                identity: identity(entity_id, None),
                payload: command.to_vec(),
            }]);
        }
        Err(InspectionProviderError::InvalidCommand("unknown command".into()))
    }
}

struct RegisteredFixtureProvider;

impl InspectionProvider for RegisteredFixtureProvider {
    fn domain(&self) -> &str {
        REGISTERED_TEST_DOMAIN
    }

    fn capture(&self, _world: &World, query: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        Ok(vec![InspectionRecord {
            identity: identity(Uuid::nil(), None),
            payload: query.to_vec(),
        }])
    }
}

fn build_registered_fixture() -> Box<dyn InspectionProvider> {
    Box::new(RegisteredFixtureProvider)
}

struct ReplacementFixtureProvider;

impl InspectionProvider for ReplacementFixtureProvider {
    fn domain(&self) -> &str {
        REGISTERED_TEST_DOMAIN
    }

    fn capture(&self, _world: &World, _query: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        Ok(Vec::new())
    }
}

struct EarlierDomainProvider;

impl InspectionProvider for EarlierDomainProvider {
    fn domain(&self) -> &str {
        "fixture.a"
    }

    fn capture(&self, _world: &World, _query: &[u8]) -> Result<Vec<InspectionRecord>, InspectionProviderError> {
        Ok(Vec::new())
    }
}

struct LocalTransport {
    session: Option<PlaySessionId>,
    frame: u64,
    app: App,
    registry: InspectionRegistry,
    spoof_session: Option<PlaySessionId>,
}

impl InspectionTransport for LocalTransport {
    fn session(&self) -> Option<PlaySessionId> {
        self.session
    }

    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        let running = self.spoof_session.or(self.session);
        self.registry
            .answer_capture(running, self.frame, request, &self.app.world)
    }

    fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        let running = self.spoof_session.or(self.session);
        self.registry
            .answer_command(running, self.frame, request, &mut self.app.world)
    }
}

fn sample_snapshot(session: PlaySessionId) -> InspectionSnapshot {
    InspectionSnapshot {
        session,
        domain: FIXTURE_DOMAIN.to_owned(),
        frame: 12,
        records: vec![InspectionRecord {
            identity: InspectionIdentity {
                entity: Uuid::from_u128(1),
                graph_revision: Some(GraphRevision {
                    graph: Uuid::from_u128(2),
                    revision: 3,
                }),
                execution: Some(4),
                source_node: Some(Uuid::from_u128(5)),
            },
            payload: OPAQUE.to_vec(),
        }],
    }
}

#[test]
fn wire_types_round_trip_through_json_and_scope_sessions() {
    let session = PlaySessionId::fresh();
    let parsed: PlaySessionId = session.to_string().parse().expect("session id parses");
    assert_eq!(parsed, session);

    let snapshot = sample_snapshot(session);
    let json = serde_json::to_string(&snapshot).expect("snapshot serializes");
    let decoded: InspectionSnapshot = serde_json::from_str(&json).expect("snapshot deserializes");
    assert_eq!(decoded, snapshot);

    let other = PlaySessionId::fresh();
    assert_eq!(snapshot.clone().scoped_to(session), Ok(snapshot.clone()));
    assert_eq!(
        snapshot.scoped_to(other),
        Err(InspectionUnavailable::StaleSession {
            requested: other,
            answered_by: session,
        })
    );

    let reasons = [
        InspectionUnavailable::Unsupported,
        InspectionUnavailable::NoSession,
        InspectionUnavailable::StaleSession {
            requested: session,
            answered_by: other,
        },
        InspectionUnavailable::SessionEnded {
            detail: "closed".to_owned(),
        },
        InspectionUnavailable::UnknownDomain {
            domain: FIXTURE_DOMAIN.to_owned(),
        },
        InspectionUnavailable::ProviderFailed {
            domain: FIXTURE_DOMAIN.to_owned(),
            detail: "failed".to_owned(),
        },
    ];
    for reason in reasons {
        let encoded = serde_json::to_string(&reason).expect("reason serializes");
        let decoded: InspectionUnavailable = serde_json::from_str(&encoded).expect("reason deserializes");
        assert_eq!(decoded, reason);
    }
}

#[test]
fn registry_prepares_and_answers_through_transport() {
    let state = Arc::new(Mutex::new(State::default()));
    let mut registry = InspectionRegistry::new();
    registry.register(FixtureProvider {
        domain: FIXTURE_DOMAIN,
        state: Arc::clone(&state),
    });

    let mut app = App::new();
    registry.prepare(&mut app);
    assert!(state.lock().unwrap().prepared);

    let session = PlaySessionId::fresh();
    let mut transport = LocalTransport {
        session: Some(session),
        frame: 9,
        app,
        registry,
        spoof_session: None,
    };

    let request = InspectionRequest {
        session,
        domain: FIXTURE_DOMAIN.to_owned(),
        query: b"hello".to_vec(),
    };
    let reply = capture_scoped(&mut transport, request).expect("capture succeeds");
    assert_eq!(reply.session, session);
    assert_eq!(reply.frame, 9);
    assert_eq!(reply.records[0].payload, b"hello");

    let command = InspectionRequest {
        session,
        domain: FIXTURE_DOMAIN.to_owned(),
        query: b"despawn".to_vec(),
    };
    let mutated = command_scoped(&mut transport, command).expect("command succeeds");
    assert_eq!(mutated.records[0].payload, b"despawn");

    let failed = transport.capture(InspectionRequest {
        session,
        domain: FIXTURE_DOMAIN.to_owned(),
        query: b"ok".to_vec(),
    });
    assert!(matches!(failed, Err(InspectionUnavailable::ProviderFailed { .. })));

    let unknown = transport.capture(InspectionRequest {
        session,
        domain: "missing".to_owned(),
        query: Vec::new(),
    });
    assert_eq!(
        unknown,
        Err(InspectionUnavailable::UnknownDomain {
            domain: "missing".to_owned(),
        })
    );

    let wrong = PlaySessionId::fresh();
    let stale = transport.capture(InspectionRequest {
        session: wrong,
        domain: FIXTURE_DOMAIN.to_owned(),
        query: Vec::new(),
    });
    assert_eq!(
        stale,
        Err(InspectionUnavailable::StaleSession {
            requested: wrong,
            answered_by: session,
        })
    );

    transport.spoof_session = Some(wrong);
    assert_eq!(
        capture_scoped(
            &mut transport,
            InspectionRequest {
                session,
                domain: FIXTURE_DOMAIN.to_owned(),
                query: b"spoofed".to_vec(),
            },
        ),
        Err(InspectionUnavailable::StaleSession {
            requested: session,
            answered_by: wrong,
        })
    );
    assert_eq!(
        command_scoped(
            &mut transport,
            InspectionRequest {
                session,
                domain: FIXTURE_DOMAIN.to_owned(),
                query: b"despawn".to_vec(),
            },
        ),
        Err(InspectionUnavailable::StaleSession {
            requested: session,
            answered_by: wrong,
        })
    );
    transport.spoof_session = None;

    transport.session = None;
    let inactive = transport.capture(InspectionRequest {
        session,
        domain: FIXTURE_DOMAIN.to_owned(),
        query: Vec::new(),
    });
    assert_eq!(inactive, Err(InspectionUnavailable::NoSession));
}

#[test]
fn unsupported_default_transport_and_history_record_behave_as_specified() {
    struct NoopTransport;
    impl InspectionTransport for NoopTransport {}

    let mut noop = NoopTransport;
    noop.set_waker(std::task::Waker::noop().clone());
    assert_eq!(noop.session(), None);
    assert_eq!(
        noop.capture(InspectionRequest {
            session: PlaySessionId::fresh(),
            domain: FIXTURE_DOMAIN.to_owned(),
            query: Vec::new(),
        }),
        Err(InspectionUnavailable::Unsupported)
    );
    assert_eq!(
        noop.command(InspectionRequest {
            session: PlaySessionId::fresh(),
            domain: FIXTURE_DOMAIN.to_owned(),
            query: Vec::new(),
        }),
        Err(InspectionUnavailable::Unsupported)
    );

    let history = PlaybackHistory::default();
    let record = history_record(&history).expect("history encodes");
    assert_eq!(record.identity.entity, Uuid::nil());
    let decoded: Vec<PlaybackHistoryEntry> =
        typed_payload::decode(PLAYBACK_HISTORY_PAYLOAD, &record.payload).expect("history decodes");
    assert!(decoded.is_empty());

    struct RecordingWaker(Arc<std::sync::atomic::AtomicUsize>);
    impl InspectionTransport for RecordingWaker {
        fn set_waker(&self, waker: std::task::Waker) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            waker.wake();
        }
    }
    struct CountWake(std::sync::atomic::AtomicUsize);
    impl std::task::Wake for CountWake {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }
    let set_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let wakes = Arc::new(CountWake(std::sync::atomic::AtomicUsize::new(0)));
    let mut inner = RecordingWaker(Arc::clone(&set_calls));
    {
        let borrowed: &mut dyn InspectionTransport = &mut inner;
        borrowed.set_waker(std::task::Waker::from(Arc::clone(&wakes)));
    }
    let boxed: Box<dyn InspectionTransport> = Box::new(inner);
    boxed.set_waker(std::task::Waker::from(Arc::clone(&wakes)));
    assert_eq!(set_calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    assert_eq!(wakes.0.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[cfg(all(feature = "remote", not(target_arch = "wasm32")))]
mod remote;
#[cfg(all(feature = "remote", not(target_arch = "wasm32")))]
mod remote_websocket;

#[test]
fn factory_registration_populates_the_registry_and_counts_domains() {
    let mut registry = InspectionRegistry::new();
    assert_eq!(registry.len(), 0);
    assert!(registry.is_empty());

    registry.register_factory(InspectionProviderFactory(build_registered_fixture));
    assert_eq!(registry.len(), 1);
    assert!(!registry.is_empty());
    assert_eq!(registry.domains(), vec![REGISTERED_TEST_DOMAIN]);

    let records = registry
        .provider(REGISTERED_TEST_DOMAIN)
        .expect("the factory provider is registered")
        .capture(&World::new(), &OPAQUE)
        .expect("the factory provider answers captures");
    assert_eq!(
        records,
        vec![InspectionRecord {
            identity: identity(Uuid::nil(), None),
            payload: OPAQUE.to_vec(),
        }]
    );

    registry.register_factory(InspectionProviderFactory(build_registered_fixture));
    assert_eq!(registry.len(), 1);
    assert_eq!(registry.domains(), vec![REGISTERED_TEST_DOMAIN]);
}

#[test]
fn a_world_without_registrations_yields_an_empty_registry() {
    assert!(InspectionRegistry::from_world(&World::new()).is_empty());
}

#[test]
fn registered_providers_are_served_sorted_by_domain() {
    let mut world = World::new();
    register_provider(&mut world, InspectionProviderFactory(build_registered_fixture));
    register_provider(
        &mut world,
        InspectionProviderFactory(|| Box::new(EarlierDomainProvider)),
    );

    let registry = InspectionRegistry::from_world(&world);

    assert_eq!(registry.domains(), vec!["fixture.a", REGISTERED_TEST_DOMAIN]);
}

#[test]
fn the_provider_registered_last_serves_a_shared_domain() {
    let mut world = World::new();
    register_provider(&mut world, InspectionProviderFactory(build_registered_fixture));
    register_provider(
        &mut world,
        InspectionProviderFactory(|| Box::new(ReplacementFixtureProvider)),
    );

    let registry = InspectionRegistry::from_world(&world);

    assert_eq!(registry.len(), 1);
    let records = registry
        .provider(REGISTERED_TEST_DOMAIN)
        .expect("the domain is served")
        .capture(&World::new(), &OPAQUE)
        .expect("the provider answers captures");
    assert!(records.is_empty());
}

#[test]
fn extending_a_registry_from_a_world_keeps_its_other_providers() {
    let mut world = World::new();
    register_provider(&mut world, InspectionProviderFactory(build_registered_fixture));
    let mut registry = InspectionRegistry::new();
    registry.register(EarlierDomainProvider);

    registry.extend_from_world(&world);

    assert_eq!(registry.domains(), vec!["fixture.a", REGISTERED_TEST_DOMAIN]);
}

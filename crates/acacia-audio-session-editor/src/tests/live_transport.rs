//! The client over a transport handed to it, as the editor's Play inspection
//! hands one, with no network between.

use acacia_inspection::{
    InspectionReply, InspectionRequest, InspectionSnapshot, InspectionTransport, InspectionUnavailable,
};

use super::*;

/// Answered commands the client remembers.
const KEPT_ANSWERS: usize = 256;
/// Unanswered commands the client takes.
const OPEN_EDITS: usize = 32;

/// A game behind a transport that answers every capture with `record` and
/// refuses every edit, counting the turns of the client's worker.
struct Game {
    session: PlaySessionId,
    record: acacia_inspection::InspectionRecord,
    turns: Arc<AtomicUsize>,
    captures: Arc<AtomicUsize>,
}

impl Game {
    fn new(turns: &Arc<AtomicUsize>, captures: &Arc<AtomicUsize>) -> Box<Self> {
        Box::new(Self {
            session: PlaySessionId::fresh(),
            record: Audio::with_queue(16).record(),
            turns: Arc::clone(turns),
            captures: Arc::clone(captures),
        })
    }
}

impl InspectionTransport for Game {
    /// The worker asks once a turn.
    fn session(&self) -> Option<PlaySessionId> {
        self.turns.fetch_add(1, Ordering::SeqCst);
        Some(self.session)
    }

    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        self.captures.fetch_add(1, Ordering::SeqCst);
        Ok(InspectionSnapshot {
            session: request.session,
            domain: request.domain,
            frame: 1,
            records: vec![self.record.clone()],
        })
    }

    fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        Err(InspectionUnavailable::ProviderFailed {
            domain: request.domain,
            detail: "the game takes no edits".to_owned(),
        })
    }
}

fn counters() -> (Arc<AtomicUsize>, Arc<AtomicUsize>) {
    (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)))
}

#[test]
fn a_transport_is_inspected_once_an_interval_however_often_the_worker_turns() {
    let (turns, captures) = counters();
    let mut client = LiveClient::from_transport(
        Game::new(&turns, &captures),
        LiveOptions {
            inspect_every: Duration::from_secs(60),
            ..quick()
        },
    )
    .unwrap();
    run_until(
        &mut client,
        || {},
        "the first inspection",
        |client| client.observation().is_some(),
    );
    let turned = turns.load(Ordering::SeqCst);
    acacia_benchmark_support::wait_until("the worker turning", Some(PATIENCE), || {
        (turns.load(Ordering::SeqCst) >= turned + 3).then_some(())
    });
    assert_eq!(captures.load(Ordering::SeqCst), 1);
}

#[test]
fn the_oldest_answers_are_forgotten_past_the_ones_kept() {
    let (turns, captures) = counters();
    let mut client = LiveClient::from_transport(Game::new(&turns, &captures), quick()).unwrap();
    run_until(
        &mut client,
        || {},
        "the first inspection",
        |client| client.observation().is_some(),
    );
    let mut sent = Vec::new();
    while sent.len() <= KEPT_ANSWERS {
        let batch: Vec<_> = (0..OPEN_EDITS.min(KEPT_ANSWERS + 1 - sent.len()))
            .map(|_| client.send(volume()).unwrap())
            .collect();
        run_until(
            &mut client,
            || {},
            "the batch answered",
            |client| {
                batch
                    .iter()
                    .all(|id| client.command(*id).is_some_and(|state| !state.is_pending()))
            },
        );
        sent.extend(batch);
    }
    assert!(client.command(sent[0]).is_none(), "The oldest answer is still kept");
    for id in &sent[1..] {
        assert!(
            matches!(client.command(*id), Some(LiveCommandState::Rejected { .. })),
            "{:?}",
            client.command(*id)
        );
    }
}

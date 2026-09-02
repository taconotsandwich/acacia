use super::*;

const FIRST: WindowClipboardRequestId = WindowClipboardRequestId(1);
const SECOND: WindowClipboardRequestId = WindowClipboardRequestId(2);

fn answer(
    request: WindowClipboardRequestId,
    outcome: WindowClipboardOutcome,
) -> WindowClipboardResult {
    WindowClipboardResult { request, outcome }
}

fn text(value: &str) -> WindowClipboardOutcome {
    WindowClipboardOutcome::Text(value.to_owned())
}

#[test]
fn a_request_stays_pending_until_the_backend_answers_it() {
    let mut exchange = WindowClipboardExchange::default();
    exchange.expect(FIRST);

    assert!(exchange.is_pending(FIRST));
    assert!(exchange.results().is_empty());

    exchange.ingest(&answer(FIRST, text("copied")));

    assert!(!exchange.is_pending(FIRST));
    assert_eq!(exchange.results(), [answer(FIRST, text("copied"))]);
}

#[test]
fn an_answer_nobody_is_waiting_for_is_discarded() {
    let mut exchange = WindowClipboardExchange::default();
    exchange.expect(FIRST);
    exchange.ingest(&answer(SECOND, text("someone else")));

    assert!(exchange.is_pending(FIRST));
    assert!(exchange.results().is_empty());
}

#[test]
fn a_request_is_answered_only_once() {
    let mut exchange = WindowClipboardExchange::default();
    exchange.expect(FIRST);
    exchange.ingest(&answer(FIRST, text("first")));
    exchange.ingest(&answer(FIRST, text("again")));

    assert_eq!(exchange.results(), [answer(FIRST, text("first"))]);
}

#[test]
fn answers_keep_arrival_order() {
    let mut exchange = WindowClipboardExchange::default();
    exchange.expect(FIRST);
    exchange.expect(SECOND);
    exchange.ingest(&answer(SECOND, WindowClipboardOutcome::Written));
    exchange.ingest(&answer(FIRST, WindowClipboardOutcome::Empty));

    assert_eq!(
        exchange.results(),
        [
            answer(SECOND, WindowClipboardOutcome::Written),
            answer(FIRST, WindowClipboardOutcome::Empty),
        ]
    );
}

#[test]
fn results_are_frame_scoped_but_outstanding_requests_survive() {
    let mut exchange = WindowClipboardExchange::default();
    exchange.expect(FIRST);
    exchange.expect(SECOND);
    exchange.ingest(&answer(FIRST, WindowClipboardOutcome::Empty));
    exchange.begin_frame();

    assert!(exchange.results().is_empty());
    assert!(exchange.is_pending(SECOND));

    exchange.ingest(&answer(SECOND, text("late but expected")));

    assert_eq!(
        exchange.results(),
        [answer(SECOND, text("late but expected"))]
    );
}

#[test]
fn losing_focus_abandons_outstanding_requests() {
    let mut exchange = WindowClipboardExchange::default();
    exchange.expect(FIRST);
    exchange.lose_focus();

    assert!(!exchange.is_pending(FIRST));

    exchange.ingest(&answer(FIRST, text("stale")));

    assert!(exchange.results().is_empty());
}

#[test]
fn losing_focus_keeps_answers_already_reported_this_frame() {
    let mut exchange = WindowClipboardExchange::default();
    exchange.expect(FIRST);
    exchange.ingest(&answer(FIRST, text("copied")));
    exchange.lose_focus();

    assert_eq!(exchange.results(), [answer(FIRST, text("copied"))]);
}

#[test]
fn only_a_read_carries_text() {
    assert_eq!(answer(FIRST, text("copied")).text(), Some("copied"));
    assert_eq!(answer(FIRST, WindowClipboardOutcome::Empty).text(), None);
    assert_eq!(answer(FIRST, WindowClipboardOutcome::Written).text(), None);
    assert_eq!(
        answer(FIRST, WindowClipboardOutcome::Unavailable).text(),
        None
    );
}

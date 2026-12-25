//! What a test logs on its own thread, by level.

use std::cell::RefCell;

thread_local! {
    static LOGGED: RefCell<Vec<(tracing::Level, String)>> = const { RefCell::new(Vec::new()) };
}

/// Keeps the level and message of every event logged on this thread.
struct Logged;

impl tracing::Subscriber for Logged {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        struct Message(String);
        impl tracing::field::Visit for Message {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
        }
        let mut message = Message(String::new());
        event.record(&mut message);
        LOGGED.with_borrow_mut(|logged| logged.push((*event.metadata().level(), message.0)));
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

/// The messages `run` logs at `level`.
pub(crate) fn logged(level: tracing::Level, run: impl FnOnce()) -> Vec<String> {
    LOGGED.with_borrow_mut(Vec::clear);
    acacia_tracing_test_support::with_subscriber(Logged, run);
    LOGGED
        .with_borrow_mut(std::mem::take)
        .into_iter()
        .filter(|(logged_at, _)| *logged_at == level)
        .map(|(_, message)| message)
        .collect()
}

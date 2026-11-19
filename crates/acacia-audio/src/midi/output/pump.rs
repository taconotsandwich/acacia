use super::*;

pub(super) enum Step {
    Sent,
    Waiting,
    Stopped,
}

pub(super) fn step(shared: &Shared, sink: &mut dyn crate::midi::backend::Output) -> Step {
    let mut state = shared.lock();
    if state.stopping {
        return Step::Stopped;
    }
    state.connected = false;
    if !state.scheduler.status().active {
        state.last_error = Some(failure::Failure::literal("audio runtime has been retired"));
        state.stopping = true;
        return Step::Stopped;
    }
    match sink.ready() {
        Ok(true) => state.connected = true,
        Ok(false) => return Step::Waiting,
        Err(error) => {
            state.failed = state.failed.saturating_add(1);
            state.last_error = Some(failure::Failure::new(&error, &shared.storage));
            state.stopping = true;
            return Step::Stopped;
        }
    }
    match state.scheduler.pop_due() {
        Ok(Some(event)) => {
            drop(state);
            let result = sink.send(event.message.as_bytes());
            let mut state = shared.lock();
            match result {
                Ok(()) => {
                    state.sent = state.sent.saturating_add(1);
                    Step::Sent
                }
                Err(error) => {
                    state.failed = state.failed.saturating_add(1);
                    state.last_error = Some(failure::Failure::new(&error, &shared.storage));
                    state.stopping = true;
                    Step::Stopped
                }
            }
        }
        Ok(None) => Step::Waiting,
        Err(error) => {
            state.last_error = Some(failure::Failure::new(&error, &shared.storage));
            state.stopping = true;
            Step::Stopped
        }
    }
}

pub(super) fn finish(shared: &Shared) {
    let mut state = shared.lock();
    state.scheduler.clear();
    state.closed = true;
    state.connected = false;
}

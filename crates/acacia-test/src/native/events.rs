use std::{cell::RefCell, fmt::Debug, rc::Rc};

use acacia_ecs::Event;
use acacia_script_host::ctx::{Events, ScriptCtx};

use super::Expect;
use crate::TestFailure;

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ObservedEvent<E> {
    pub value: E,
    pub frame: u64,
    pub fixed_tick: u64,
}

struct ProbeState<E> {
    entries: Vec<ObservedEvent<E>>,
    last_frame: Option<u64>,
}

/// A case-owned view of the normal engine event stream, captured every update.
#[derive(Clone)]
pub struct EventProbe<E>(Rc<RefCell<ProbeState<E>>>);

impl<E: Event + Clone> EventProbe<E> {
    pub(crate) fn new() -> Self {
        Self(Rc::new(RefCell::new(ProbeState {
            entries: Vec::new(),
            last_frame: None,
        })))
    }

    pub fn entries(&self) -> Vec<ObservedEvent<E>> {
        self.0.borrow().entries.clone()
    }

    pub fn values(&self) -> Vec<E> {
        self.0
            .borrow()
            .entries
            .iter()
            .map(|entry| entry.value.clone())
            .collect()
    }

    pub fn count(&self) -> usize {
        self.0.borrow().entries.len()
    }

    #[track_caller]
    pub fn expect_count(&self, expected: usize) -> Result<(), TestFailure> {
        Expect::equal(expected, self.count())
    }

    #[track_caller]
    pub fn expect_values(&self, expected: &[E]) -> Result<(), TestFailure>
    where
        E: PartialEq + Debug,
    {
        Expect::sequence_equal(expected, &self.values())
    }
}

pub(super) trait CaptureEvents {
    fn capture(&self, cx: &ScriptCtx<'_>, frame: u64, fixed_tick: u64);
}

impl<E: Event + Clone> CaptureEvents for EventProbe<E> {
    fn capture(&self, cx: &ScriptCtx<'_>, frame: u64, fixed_tick: u64) {
        let mut state = self.0.borrow_mut();
        if state.last_frame == Some(frame) {
            return;
        }
        state
            .entries
            .extend(Events::read::<E>(cx).iter().cloned().map(|value| ObservedEvent {
                value,
                frame,
                fixed_tick,
            }));
        state.last_frame = Some(frame);
    }
}

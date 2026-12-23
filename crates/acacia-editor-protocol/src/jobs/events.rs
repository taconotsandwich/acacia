//! What a host tells of its session, kept until every reader had time to read it.

use crate::{agentic::ObserveArguments, jobs::new_session_id};
use acacia_scripting_tools::RouteError;
use serde_json::{Value, json};
use std::collections::VecDeque;

/// How many events a log keeps. A reader further behind is told of a gap.
const KEPT_EVENTS: usize = 128;

const MAX_DATA_BYTES: usize = 8 * 1024;

/// The events of one session, numbered in the order they were told.
#[derive(Debug)]
pub struct EventLog {
    id: String,
    sequence: u64,
    events: VecDeque<Value>,
}

impl Default for EventLog {
    fn default() -> Self {
        Self {
            id: new_session_id(),
            sequence: 0,
            events: VecDeque::new(),
        }
    }
}

impl EventLog {
    /// The session, which its cursors and its job ids name.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn push(&mut self, topic: &str, mut data: Value) {
        let encoded = data.to_string();
        if encoded.len() > MAX_DATA_BYTES {
            let preview = &encoded[..encoded.floor_char_boundary(1024)];
            data = json!({"truncated":true,"originalBytes":encoded.len(),"preview":preview});
        }
        self.sequence += 1;
        self.events
            .push_back(json!({"sequence":self.sequence,"topic":topic,"data":data}));
        if self.events.len() > KEPT_EVENTS {
            self.events.pop_front();
        }
    }

    /// The page of events after the cursor of `args`, on their topic.
    pub fn observe(&self, args: ObserveArguments) -> Result<Value, RouteError> {
        let limit = args.bounded_limit()?;
        let cursor = match args.cursor {
            None => 0,
            Some(cursor) => {
                let (id, sequence) = cursor
                    .rsplit_once(':')
                    .ok_or_else(|| RouteError::new("invalid_cursor", "Use a cursor returned by this session"))?;
                if id != self.id {
                    return Err(RouteError::new(
                        "session_changed",
                        "The cursor belongs to another session; start observing without a cursor",
                    ));
                }
                sequence
                    .parse::<u64>()
                    .ok()
                    .filter(|value| *value <= self.sequence)
                    .ok_or_else(|| RouteError::new("invalid_cursor", "Cursor is beyond the current event sequence"))?
            }
        };
        let oldest = self
            .events
            .front()
            .and_then(|value| value["sequence"].as_u64())
            .unwrap_or(self.sequence + 1);
        let mut next = cursor;
        let mut page = Vec::new();
        for event in self
            .events
            .iter()
            .filter(|event| event["sequence"].as_u64().is_some_and(|sequence| sequence > cursor))
        {
            next = event["sequence"].as_u64().unwrap_or(next);
            if args.topic.as_ref().is_none_or(|topic| {
                event["topic"]
                    .as_str()
                    .is_some_and(|name| name == topic || topic == "*")
            }) {
                page.push(event);
                if page.len() == limit {
                    break;
                }
            }
        }
        Ok(json!({
            "events": page,
            "cursor": format!("{}:{next}", self.id),
            "gap": cursor.saturating_add(1) < oldest,
            "oldestSequence": oldest,
            "hasMore": next < self.sequence,
        }))
    }
}

#[cfg(test)]
#[path = "../tests/jobs/events.rs"]
mod tests;

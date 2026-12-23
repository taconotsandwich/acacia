//! What a play child writes to its standard error, as logs of its game.
//!
//! A managed script's log call takes two ways to the editor. It is a log in the
//! child's next answer, and it is an event of the child's tracing output, which
//! goes to standard error when its level passes the filter there. The answer's
//! log names the script and the level, so it is the one the editor shows, and
//! the event is held back until that log arrives. Only a child that ended
//! without sending the log has the event's lines shown in its place.

use std::collections::VecDeque;

use acacia_process_supervisor::{MAX_STDERR_LINES, StderrLines};

use crate::{PlayLog, PlayLogLevel};

/// The source every line of a child's standard error is shown under.
const SOURCE: &str = "stderr";

/// The part of a tracing line that says a managed script's log call wrote it:
/// the module of `acacia_debug_log`, which every such call goes through.
const SCRIPT_LOG_TARGET: &str = " acacia_scripting_ffi::ffi::debug::log: ";

/// The field that ends a script log event, behind a message of any length.
const CATEGORY_FIELD: &str = " category=";

/// How many events and logs wait for their counterpart. The two halves of one
/// log call are at most one answer apart, and no more lines than this are read
/// between two answers.
const MAX_UNPAIRED: usize = MAX_STDERR_LINES;

#[derive(Debug, Default)]
pub(super) struct ChildStderr {
    /// The lines of an event whose last line has not been read.
    open: Option<Vec<String>>,
    /// The events whose log has not arrived.
    events: VecDeque<ScriptLogEvent>,
    /// The messages of the logs whose event has not been read, among them every
    /// log that never becomes one.
    messages: VecDeque<String>,
}

impl ChildStderr {
    /// Take note of the logs an answer brought.
    pub(super) fn answered(&mut self, logs: &[PlayLog]) {
        for log in logs {
            // A line loses its carriage return where it is read.
            let message = log.message.replace("\r\n", "\n");
            match self.events.iter().position(|event| event.message == message) {
                Some(event) => {
                    self.events.remove(event);
                }
                None => push_bounded(&mut self.messages, message),
            }
        }
    }

    /// The lines to show, in the order the child wrote them. `ended` says that
    /// the child is gone, and with it every log it had not sent.
    pub(super) fn read(&mut self, read: StderrLines, ended: bool) -> Vec<PlayLog> {
        let mut shown = Vec::new();
        if read.discarded > 0 {
            // What was dropped followed the last line read before.
            shown.extend(self.open.take().into_iter().flatten());
            shown.push(format!(
                "{} lines were dropped here, written faster than the editor took them",
                read.discarded
            ));
        }
        for line in read.lines {
            let mut lines = match self.open.take() {
                Some(lines) => lines,
                None if line.contains(SCRIPT_LOG_TARGET) => Vec::new(),
                None => {
                    shown.push(line);
                    continue;
                }
            };
            let ends_event = ends_event(&line);
            lines.push(line);
            if !ends_event {
                self.open = Some(lines);
                continue;
            }
            let Some(message) = logged_message(&lines) else {
                shown.append(&mut lines);
                continue;
            };
            match self.messages.iter().position(|logged| *logged == message) {
                Some(logged) => {
                    self.messages.remove(logged);
                }
                None if ended => shown.append(&mut lines),
                None => push_bounded(&mut self.events, ScriptLogEvent { lines, message }),
            }
        }
        if ended {
            let held = self.events.drain(..).flat_map(|event| event.lines);
            shown.splice(..0, held);
            shown.extend(self.open.take().into_iter().flatten());
        }
        shown
            .into_iter()
            .map(|line| PlayLog::new(PlayLogLevel::Warn, line, SOURCE))
            .collect()
    }
}

/// One script log call as the child's tracing output wrote it.
#[derive(Debug)]
struct ScriptLogEvent {
    /// One line, or as many as the message has.
    lines: Vec<String>,
    message: String,
}

/// Whether `line` is the last one of the script log event it belongs to.
fn ends_event(line: &str) -> bool {
    line.rsplit_once(CATEGORY_FIELD)
        .is_some_and(|(_, category)| category.len() > 1 && category.starts_with('"') && category.ends_with('"'))
}

/// The message of a whole script log event, which stands between the category
/// in brackets, or `Assert`, and the field that quotes the category.
fn logged_message(lines: &[String]) -> Option<String> {
    let text = lines.join("\n");
    let (_, event) = text.split_once(SCRIPT_LOG_TARGET)?;
    let (event, quoted_category) = event.rsplit_once(CATEGORY_FIELD)?;
    let event = event.strip_prefix('[')?;
    event.match_indices("] ").find_map(|(end, bracket)| {
        let label = &event[..end];
        (label == "Assert" || format!("{label:?}") == quoted_category).then(|| event[end + bracket.len()..].to_owned())
    })
}

/// Queue `item`, in the place of the oldest when the queue is full.
fn push_bounded<T>(queue: &mut VecDeque<T>, item: T) {
    if queue.len() == MAX_UNPAIRED {
        queue.pop_front();
    }
    queue.push_back(item);
}

#[cfg(test)]
#[path = "../tests/lib/child_stderr.rs"]
mod tests;

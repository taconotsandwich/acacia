use acacia_process_supervisor::StderrLines;

use super::{ChildStderr, MAX_UNPAIRED};
use crate::{PlayLog, PlayLogLevel};

/// The prefix the child's tracing output gives an event of `level`.
fn event(level: &str, rest: &str) -> String {
    format!("2026-01-02T03:04:05.678901Z {level:>5} acacia_scripting_ffi::ffi::debug::log: {rest}")
}

fn written(text: &str) -> StderrLines {
    StderrLines {
        lines: text.lines().map(str::to_owned).collect(),
        discarded: 0,
    }
}

fn messages(logs: Vec<PlayLog>) -> Vec<String> {
    logs.into_iter().map(|log| log.message).collect()
}

fn script_log(message: &str) -> PlayLog {
    PlayLog::new(PlayLogLevel::Warn, message, "csharp:Game.cs:7")
}

#[test]
fn each_line_is_a_warning_from_stderr() {
    let shown = ChildStderr::default().read(written("first\n  second"), false);

    let read: Vec<_> = shown
        .iter()
        .map(|log| (log.level, log.message.as_str(), log.source.as_str()))
        .collect();
    assert_eq!(
        read,
        [
            (PlayLogLevel::Warn, "first", "stderr"),
            (PlayLogLevel::Warn, "  second", "stderr"),
        ]
    );
}

#[test]
fn a_script_log_the_answer_brought_is_not_shown_again_whichever_is_read_first() {
    for (event, message) in [
        (event("WARN", "[General] low fuel category=\"General\""), "low fuel"),
        (event("ERROR", "[Assert] a > b category=\"General\""), "a > b"),
        (
            event("WARN", "[a] \"b\"] low fuel category=\"a] \\\"b\\\"\""),
            "low fuel",
        ),
        (event("WARN", "[]  category=\"\""), ""),
        (
            event("WARN", "[Net] lost\n\nat category=\"x\" of 3\n category=\"Net\""),
            "lost\r\n\r\nat category=\"x\" of 3\r\n",
        ),
    ] {
        let lines = format!("before\n{event}\nafter");

        let mut log_first = ChildStderr::default();
        log_first.answered(&[script_log(message)]);
        assert_eq!(messages(log_first.read(written(&lines), false)), ["before", "after"]);
        assert_eq!(messages(log_first.read(StderrLines::default(), true)), [""; 0]);

        let mut event_first = ChildStderr::default();
        assert_eq!(messages(event_first.read(written(&lines), false)), ["before", "after"]);
        event_first.answered(&[script_log(message)]);
        assert_eq!(messages(event_first.read(StderrLines::default(), true)), [""; 0]);
    }
}

#[test]
fn one_log_stands_for_one_event() {
    let twice = event("WARN", "[General] again category=\"General\"");
    let mut stderr = ChildStderr::default();
    stderr.answered(&[script_log("again")]);
    assert_eq!(
        messages(stderr.read(written(&format!("{twice}\n{twice}")), false)),
        [""; 0]
    );

    assert_eq!(messages(stderr.read(StderrLines::default(), true)), [twice]);
}

#[test]
fn a_child_that_ended_has_the_logs_it_never_sent_shown_in_their_place() {
    let sent = event("WARN", "[General] sent category=\"General\"");
    let held = event("WARN", "[General] held category=\"General\"");
    let last = event("ERROR", "[General] last\nwords category=\"General\"");
    let cut = event("ERROR", "[General] cut");
    let mut stderr = ChildStderr::default();
    assert_eq!(
        messages(stderr.read(written(&format!("{sent}\n{held}")), false)),
        [""; 0]
    );
    stderr.answered(&[script_log("sent")]);

    let shown = stderr.read(written(&format!("panicked\n{last}\naborting\n{cut}")), true);

    let expected = format!("{held}\npanicked\n{last}\naborting\n{cut}");
    assert_eq!(messages(shown), expected.lines().collect::<Vec<_>>());
    assert_eq!(messages(stderr.read(StderrLines::default(), true)), [""; 0]);
}

#[test]
fn an_event_split_between_two_reads_is_still_one_event() {
    let mut stderr = ChildStderr::default();
    stderr.answered(&[script_log("two\nlines")]);

    assert_eq!(
        messages(stderr.read(written(&event("WARN", "[General] two")), false)),
        [""; 0]
    );
    assert_eq!(
        messages(stderr.read(written("lines category=\"General\"\nplain"), false)),
        ["plain"]
    );
}

#[test]
fn an_event_without_its_category_is_shown_as_it_is() {
    let other = event("WARN", "low fuel category=\"General\"");
    let unquoted = event("WARN", "[General] low category=\"");
    let mut stderr = ChildStderr::default();

    assert_eq!(messages(stderr.read(written(&other), false)), [other.as_str()]);
    assert_eq!(messages(stderr.read(written(&unquoted), false)), [""; 0]);
    assert_eq!(messages(stderr.read(StderrLines::default(), true)), [unquoted]);
}

#[test]
fn dropped_lines_are_counted_where_they_were() {
    let cut = event("WARN", "[General] cut");
    let mut stderr = ChildStderr::default();
    assert_eq!(messages(stderr.read(written(&cut), false)), [""; 0]);

    let shown = stderr.read(
        StderrLines {
            lines: vec!["next".to_owned()],
            discarded: 3,
        },
        false,
    );

    assert_eq!(
        messages(shown),
        [
            cut.as_str(),
            "3 lines were dropped here, written faster than the editor took them",
            "next",
        ]
    );
}

#[test]
fn logs_that_are_no_event_make_room_for_the_newest() {
    let logs: Vec<_> = (0..=MAX_UNPAIRED).map(|log| script_log(&log.to_string())).collect();
    let mut stderr = ChildStderr::default();
    stderr.answered(&logs);
    let oldest = event("WARN", "[General] 0 category=\"General\"");
    let next = event("WARN", "[General] 1 category=\"General\"");

    let shown = stderr.read(written(&format!("{oldest}\n{next}")), true);

    assert_eq!(messages(shown), [oldest]);
}

use std::sync::atomic::{AtomicBool, Ordering};

/// Prefix of the single machine-readable line the launcher tails out of this
/// process's log to decide whether the project actually opened.
// Keep in sync with `EDITOR_READY_LINE_PREFIX` in
// crates/acacia-launcher/src/launch.rs, which parses these lines.
const EDITOR_READY_LINE_PREFIX: &str = "ACACIA_EDITOR_READY";

/// The launcher stops watching at the first verdict, so a startup that already
/// named a failure must not be talked over by the later "the shell came up" ok.
static REPORTED: AtomicBool = AtomicBool::new(false);

pub(super) fn report_startup_ready() {
    report(format!("{EDITOR_READY_LINE_PREFIX} ok"));
}

pub(super) fn report_startup_failed(reason: &str) {
    report(format!(
        "{EDITOR_READY_LINE_PREFIX} failed {}",
        single_line(reason)
    ));
}

fn report(line: String) {
    if REPORTED.swap(true, Ordering::SeqCst) {
        return;
    }
    // stderr: the launcher redirects both of this process's streams into the
    // same log, and stderr is unbuffered so the verdict lands before whatever
    // the shell does next.
    eprintln!("{line}");
}

/// A verdict occupies exactly one line, so a multi-line error has to be
/// flattened before it can carry its reason across at all.
fn single_line(reason: &str) -> String {
    let words = reason.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() {
        "unknown error".to_string()
    } else {
        words
    }
}

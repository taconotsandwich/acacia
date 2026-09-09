use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use acacia_script_rs::{script, ScriptCtx, Update};
use acacia_ui::script::{UiActionEvent, UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui::UiElementId;

mod mounted;
pub(crate) use mounted::{script_ui_plugin_mounted_instance, script_ui_plugin_mounted_stage};
mod quit;
pub(crate) use quit::script_ui_plugin_quit_count;

/// "No such observation": distinct from every real code, since a refusal code
/// and an action kind are both small.
const NONE: u32 = u32::MAX;

/// The element the driver addresses. Nothing mounts that slot, so the host's
/// answer is a refusal - which is still a full round trip: queued here, applied
/// there, and reported back in the snapshot this script reads next frame.
const TARGET_SLOT: u64 = 9;
const TARGET_GENERATION: u32 = 1;

static READER_UPDATES: AtomicUsize = AtomicUsize::new(0);
static SNAPSHOT_FRAME: AtomicU64 = AtomicU64::new(0);
static SNAPSHOT_RESULTS: AtomicUsize = AtomicUsize::new(0);
static RESULT_COMMAND: AtomicU64 = AtomicU64::new(0);
static RESULT_ERROR: AtomicU32 = AtomicU32::new(NONE);
static ACTION_COUNT: AtomicUsize = AtomicUsize::new(0);
static ACTION_KIND: AtomicU32 = AtomicU32::new(NONE);
static ACTION_WINDOW: AtomicU64 = AtomicU64::new(0);
static ACTION_TEXT_LEN: AtomicUsize = AtomicUsize::new(0);
static DRIVER_UPDATES: AtomicUsize = AtomicUsize::new(0);
static QUEUED: AtomicUsize = AtomicUsize::new(0);
static DECLARED: AtomicUsize = AtomicUsize::new(0);
static FIRST_COMMAND: AtomicU64 = AtomicU64::new(0);

/// Read the committed snapshot and this frame's actions.
#[script(access(resource_read(UiPresentationSnapshot), event_read(UiActionEvent)))]
#[derive(Default, Clone)]
struct Reader {
    /// Actions this instance has seen, kept as script state.
    seen: u32,
}

impl Update for Reader {
    fn update(&mut self, cx: &mut ScriptCtx) {
        READER_UPDATES.fetch_add(1, Ordering::SeqCst);
        let actions = cx.events::<UiActionEvent>();
        self.seen += actions.len() as u32;
        ACTION_COUNT.store(actions.len(), Ordering::SeqCst);
        match actions.first() {
            Some(action) => {
                ACTION_KIND.store(action.kind().to_u32(), Ordering::SeqCst);
                ACTION_WINDOW.store(action.window(), Ordering::SeqCst);
                ACTION_TEXT_LEN.store(action.text().map_or(0, str::len), Ordering::SeqCst);
            }
            None => {
                ACTION_KIND.store(NONE, Ordering::SeqCst);
                ACTION_WINDOW.store(0, Ordering::SeqCst);
                ACTION_TEXT_LEN.store(0, Ordering::SeqCst);
            }
        }
        let Some(snapshot) = cx.resource::<UiPresentationSnapshot>() else {
            return;
        };
        SNAPSHOT_FRAME.store(snapshot.frame(), Ordering::SeqCst);
        let results = snapshot.command_results();
        SNAPSHOT_RESULTS.store(results.len(), Ordering::SeqCst);
        match results.first() {
            Some(result) => {
                RESULT_COMMAND.store(result.command.get() as u64, Ordering::SeqCst);
                RESULT_ERROR.store(
                    result.error.get().map_or(NONE, |error| error.to_u32()),
                    Ordering::SeqCst,
                );
            }
            None => {
                RESULT_COMMAND.store(0, Ordering::SeqCst);
                RESULT_ERROR.store(NONE, Ordering::SeqCst);
            }
        }
    }
}

/// Queue one command on the frame it first runs, and never again: the host
/// looks at what one write produced, not at a growing pile.
#[script(access(resource_write(UiPresentationCommands)))]
#[derive(Default, Clone)]
struct Driver {
    /// Whether this instance has already written its command.
    wrote: bool,
}

impl Update for Driver {
    fn update(&mut self, cx: &mut ScriptCtx) {
        DRIVER_UPDATES.fetch_add(1, Ordering::SeqCst);
        if self.wrote {
            return;
        }
        let Some(mut commands) = cx.resource_mut::<UiPresentationCommands>() else {
            return;
        };
        let target = UiElementId::new(TARGET_SLOT, TARGET_GENERATION);
        commands.declare_access(target);
        let command = commands.set_text(target, "from the plugin");
        FIRST_COMMAND.store(command.get() as u64, Ordering::SeqCst);
        QUEUED.store(commands.commands().len(), Ordering::SeqCst);
        DECLARED.store(commands.declared_access().len(), Ordering::SeqCst);
        self.wrote = true;
    }
}

/// Number of `Reader::update` calls so far.
pub(crate) fn script_ui_plugin_reader_updates() -> usize {
    READER_UPDATES.load(Ordering::SeqCst)
}

/// The frame the last snapshot the reader saw was published on.
pub(crate) fn script_ui_plugin_snapshot_frame() -> u64 {
    SNAPSHOT_FRAME.load(Ordering::SeqCst)
}

/// Command results carried by the last snapshot the reader saw.
pub(crate) fn script_ui_plugin_snapshot_results() -> usize {
    SNAPSHOT_RESULTS.load(Ordering::SeqCst)
}

/// The command the first of those results answers.
pub(crate) fn script_ui_plugin_result_command() -> u64 {
    RESULT_COMMAND.load(Ordering::SeqCst)
}

/// That result's refusal code, or `u32::MAX` when it was served or absent.
pub(crate) fn script_ui_plugin_result_error() -> u32 {
    RESULT_ERROR.load(Ordering::SeqCst)
}

/// Actions the reader's last update read.
pub(crate) fn script_ui_plugin_action_count() -> usize {
    ACTION_COUNT.load(Ordering::SeqCst)
}

/// The first of those actions' kind, or `u32::MAX` when there was none.
pub(crate) fn script_ui_plugin_action_kind() -> u32 {
    ACTION_KIND.load(Ordering::SeqCst)
}

/// The window that action names.
pub(crate) fn script_ui_plugin_action_window() -> u64 {
    ACTION_WINDOW.load(Ordering::SeqCst)
}

/// Length of that action's text, which lives in the event's own arena.
pub(crate) fn script_ui_plugin_action_text_len() -> usize {
    ACTION_TEXT_LEN.load(Ordering::SeqCst)
}

/// Number of `Driver::update` calls so far.
pub(crate) fn script_ui_plugin_driver_updates() -> usize {
    DRIVER_UPDATES.load(Ordering::SeqCst)
}

/// Commands the queue held right after the driver wrote.
pub(crate) fn script_ui_plugin_queued() -> usize {
    QUEUED.load(Ordering::SeqCst)
}

/// Elements the driver had declared access to right after it wrote.
pub(crate) fn script_ui_plugin_declared() -> usize {
    DECLARED.load(Ordering::SeqCst)
}

/// The identity the host handed back for the driver's command.
pub(crate) fn script_ui_plugin_first_command() -> u64 {
    FIRST_COMMAND.load(Ordering::SeqCst)
}

/// Reset the observations so a test starts from a known baseline.
pub(crate) fn script_ui_plugin_reset() {
    mounted::reset();
    quit::reset();
    READER_UPDATES.store(0, Ordering::SeqCst);
    SNAPSHOT_FRAME.store(0, Ordering::SeqCst);
    SNAPSHOT_RESULTS.store(0, Ordering::SeqCst);
    RESULT_COMMAND.store(0, Ordering::SeqCst);
    RESULT_ERROR.store(NONE, Ordering::SeqCst);
    ACTION_COUNT.store(0, Ordering::SeqCst);
    ACTION_KIND.store(NONE, Ordering::SeqCst);
    ACTION_WINDOW.store(0, Ordering::SeqCst);
    ACTION_TEXT_LEN.store(0, Ordering::SeqCst);
    DRIVER_UPDATES.store(0, Ordering::SeqCst);
    QUEUED.store(0, Ordering::SeqCst);
    DECLARED.store(0, Ordering::SeqCst);
    FIRST_COMMAND.store(0, Ordering::SeqCst);
}

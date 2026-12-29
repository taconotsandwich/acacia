//! How a frontend that draws only when something changes learns that the
//! session did.
//!
//! The session thread keeps three things for it in a [`SessionFeed`]: a
//! revision raised whenever something the panels show changed, the latest
//! [`SessionFrame`] it has not taken yet, and the results of the commands it
//! submitted without waiting. On its own side, the thread's
//! [`Pump`] decides when a tick is due and whether a tick or a served message
//! changed anything the frontend shows -- the snapshot, the dock, or what a
//! tick made -- and wakes the frontend when one did. A tick that only made
//! surface images or a profiler update wakes it without raising the
//! revision: they have to be drawn, but the panels around them show nothing
//! new. A tick that changed nothing wakes nobody, so an idle editor stays
//! idle.
//!
//! A tick is due when a message was served, when something woke the thread,
//! and when the last tick said the session has work of its own: at once
//! while something is under way, at a time when only a timer runs. With none
//! of those the thread waits for its next message, however long that takes.

use std::fmt;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::Waker;
use std::time::{Duration, Instant};

use acacia_editor::session::EditorCommandResult;
use acacia_editor::state::{EditorPanelSnapshot, SnapshotHandle};

use super::frame::{DockView, FrameFacts, SessionFrame, Tick};
use super::thumbnails::{AssetThumbnails, ThumbnailShelf, WantedThumbnails};

/// What the session thread has for the frontend, shared by every handle.
#[derive(Default)]
pub(super) struct SessionFeed {
    revision: AtomicU64,
    /// Raised with the revision whenever the dock the frontend draws changed.
    dock_revision: AtomicU64,
    parked: Mutex<Option<SessionFrame>>,
    /// Results of submitted commands the frontend has not taken yet.
    submitted: Mutex<Vec<EditorCommandResult>>,
    /// Submitted commands that have not run yet.
    pending: AtomicUsize,
    pub(super) thumbnails: ThumbnailShelf,
}

impl SessionFeed {
    /// Count a submitted command until [`Self::submit`] gives its result.
    pub(super) fn queue(&self) {
        self.pending.fetch_add(1, Ordering::AcqRel);
    }

    pub(super) fn submit(&self, result: EditorCommandResult) {
        self.submitted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(result);
        self.pending.fetch_sub(1, Ordering::AcqRel);
    }

    pub(super) fn pending(&self) -> bool {
        self.pending.load(Ordering::Acquire) > 0
    }

    pub(super) fn take_submitted(&self) -> Vec<EditorCommandResult> {
        std::mem::take(&mut *self.submitted.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub(super) fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    pub(super) fn dock_revision(&self) -> u64 {
        self.dock_revision.load(Ordering::Acquire)
    }

    pub(super) fn take(&self) -> Option<SessionFrame> {
        self.parked.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// The DOM writes the frame not taken yet carries, ahead of it.
    pub(super) fn take_presentation(&self) -> Vec<crate::presentation::EditorDomOp> {
        self.parked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .map(|frame| std::mem::take(&mut frame.presentation))
            .unwrap_or_default()
    }

    fn park(&self, frame: SessionFrame) {
        let mut parked = self.parked.lock().unwrap_or_else(PoisonError::into_inner);
        let frame = match parked.take() {
            Some(older) => frame.absorb(older),
            None => frame,
        };
        *parked = Some(frame);
    }
}

impl fmt::Debug for SessionFeed {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SessionFeed")
            .field("revision", &self.revision())
            .finish_non_exhaustive()
    }
}

/// How the session advances for a frontend without being asked.
struct Frames {
    /// The least time from one tick to the next.
    interval: Duration,
    waker: Waker,
    /// When the next tick is due; `None` while nothing asks for one.
    due: Option<Instant>,
    /// The earliest the next tick may run: one interval after the last.
    earliest: Instant,
}

/// The session thread's side of the feed.
pub(super) struct Pump {
    feed: Arc<SessionFeed>,
    frames: Option<Frames>,
    snapshots: SnapshotHandle,
    /// The snapshot contents the frontend was last told about.
    seen: Arc<EditorPanelSnapshot>,
    /// The dock the frontend was last told about.
    dock: Option<DockView>,
    /// The frame facts the frontend was last told about.
    facts: Option<FrameFacts>,
    /// The thumbnails asked for and the revision when they were last made.
    stocked: Option<(u64, u64)>,
}

impl Pump {
    pub(super) fn new(feed: Arc<SessionFeed>, snapshots: SnapshotHandle) -> Self {
        let seen = snapshots.read().snapshot;
        Self {
            feed,
            frames: None,
            snapshots,
            seen,
            dock: None,
            facts: None,
            stocked: None,
        }
    }

    /// Tick from now on whenever the session has work, no more often than
    /// every `interval`, and wake `waker` whenever a tick or a served message
    /// changed something the frontend shows.
    pub(super) fn run_frames(&mut self, interval: Duration, waker: Waker) {
        let now = Instant::now();
        self.frames = Some(Frames {
            interval,
            waker,
            due: Some(now),
            earliest: now,
        });
    }

    /// Have a tick come for what a served message, or whatever woke the
    /// thread, left the session to do: now, or once one interval has passed
    /// since the last tick.
    pub(super) fn ask_tick(&mut self) {
        if let Some(frames) = &mut self.frames {
            let at = frames.earliest.max(Instant::now());
            frames.due = Some(frames.due.map_or(at, |due| due.min(at)));
        }
    }

    /// How long the thread may wait for a message before the next tick falls
    /// due; `None` while no tick is due at all.
    pub(super) fn until_tick(&self) -> Option<Duration> {
        let due = self.frames.as_ref()?.due?;
        Some(due.saturating_duration_since(Instant::now()))
    }

    pub(super) fn tick_due(&self) -> bool {
        self.until_tick().is_some_and(|wait| wait.is_zero())
    }

    /// Take in what one tick made, and the dock it left. The next tick is
    /// due when this one said the session has work, one interval on at the
    /// soonest: a tick that ran late does not make the next ones hurry to
    /// catch up. One that left C# editor code's posted work due has the next
    /// tick due at once.
    pub(super) fn ticked(&mut self, tick: Option<Tick>, dock: Option<DockView>) {
        let work_due = tick.as_ref().is_some_and(|tick| tick.editor_code.work_due);
        let left = tick.as_ref().and_then(|tick| tick.due);
        if let Some(frames) = &mut self.frames {
            let now = Instant::now();
            frames.earliest = (frames.due.unwrap_or(now) + frames.interval).max(now);
            frames.due = if work_due {
                Some(now)
            } else {
                left.map(|at| at.max(frames.earliest))
            };
        }
        let mut news = self.shown_changed(dock);
        let mut redraw = false;
        if let Some(Tick {
            mut frame,
            refreshed,
            windows_updated,
            editor_code: _,
            due: _,
        }) = tick
        {
            let facts = frame.facts();
            let seen = self.facts.as_ref();
            // An update the profiler panel already shows would only have the
            // frontend republish it.
            if seen.is_some_and(|seen| seen.same_profiler(&facts)) {
                frame.profiler = None;
            }
            news |= refreshed
                || frame.rebuild_prompt.is_some()
                || !frame.window_close_prompts.is_empty()
                || !frame.notifications.is_empty()
                || frame.close_requested
                || !seen.is_some_and(|seen| seen.same_besides_profiler(&facts));
            // A new profiler update, like an image, only has to be drawn: it
            // streams in on every tick while the profiler records, and the
            // panels around it show nothing new. So do presentation writes,
            // which the frontend's UI world lays out itself.
            redraw =
                frame.carries_images() || frame.profiler.is_some() || windows_updated || !frame.presentation.is_empty();
            self.facts = Some(facts);
            if news || redraw {
                self.feed.park(frame);
            }
        }
        if news {
            self.announce();
        } else if redraw {
            self.wake();
        }
    }

    /// Make the thumbnails the frontend wants with `make`, unless neither what
    /// it wants nor anything the panels show changed since they were last
    /// made, and wake it when they came out different.
    pub(super) fn make_thumbnails(&mut self, make: impl FnOnce(&WantedThumbnails) -> AssetThumbnails) {
        let revision = self.feed.revision();
        if self.stocked == Some((self.feed.thumbnails.asked(), revision)) {
            return;
        }
        let (asked, wanted) = self.feed.thumbnails.wanted();
        self.stocked = Some((asked, revision));
        if self.feed.thumbnails.shelve(make(&wanted)) {
            self.wake();
        }
    }

    /// Take in what a served message changed, before its caller hears back.
    pub(super) fn served(&mut self, dock: Option<DockView>) {
        if self.shown_changed(dock) {
            self.announce();
        }
    }

    /// Take in what a submitted job changed, and wake the frontend even when
    /// it changed nothing shown: nobody waited for the job, so the frontend
    /// learns that it ran only by looking.
    pub(super) fn submitted(&mut self, dock: Option<DockView>) {
        if self.shown_changed(dock) {
            self.announce();
        } else {
            self.wake();
        }
    }

    /// Whether the snapshot or the dock says something the frontend was not
    /// told yet.
    fn shown_changed(&mut self, dock: Option<DockView>) -> bool {
        let snapshot = self.snapshot_changed();
        let docked = self.dock != dock;
        if docked {
            self.feed.dock_revision.fetch_add(1, Ordering::AcqRel);
        }
        self.dock = dock;
        snapshot || docked
    }

    /// Whether the published snapshot says something the last one seen did
    /// not. Every publish is a new version, even an identical one, so the
    /// contents are what count.
    fn snapshot_changed(&mut self) -> bool {
        let current = self.snapshots.read().snapshot;
        if Arc::ptr_eq(&current, &self.seen) {
            return false;
        }
        let changed = *current != *self.seen;
        self.seen = current;
        changed
    }

    /// Tell the frontend the panels have something new to show.
    fn announce(&self) {
        self.feed.revision.fetch_add(1, Ordering::AcqRel);
        self.wake();
    }

    /// Have the frontend draw a frame.
    fn wake(&self) {
        if let Some(frames) = &self.frames {
            frames.waker.wake_by_ref();
        }
    }
}

use acacia_ecs::{Event, Resource, World};

use super::AppExit;

/// Whether the application as a whole currently holds input focus.
///
/// The platform reports focus per *window*; this resource is the aggregate the
/// windowing backend derives from it - true while at least one window of this
/// application is focused. The backend re-derives it as each per-window event
/// arrives, and [`ApplicationSignalCursor`] samples it once a frame: that is
/// what makes moving focus between two windows of the same application a
/// non-event, because the unfocus and the focus land in the same frame and the
/// sampled value never changed.
///
/// A headless app has no windows and therefore never holds focus.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ApplicationFocus {
    focused: bool,
}

impl ApplicationFocus {
    pub const fn focused(self) -> bool {
        self.focused
    }

    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }
}

impl Resource for ApplicationFocus {}

/// What the platform has told the application about its lifecycle beyond
/// focus: whether it is suspended, and how many low-memory warnings it sent.
///
/// The windowing backend sets it from the platform's own events: Android
/// stopping and restarting the activity, iOS moving the app out of and back
/// into the foreground, a browser putting the page in its back/forward cache.
/// A desktop app is never suspended, and only iOS and Android warn of low
/// memory. [`ApplicationSignalCursor`] samples it once a frame, as it samples
/// [`ApplicationFocus`], so a suspension that ends before the next sample is
/// not an event. Warnings are counted, so one between two samples is never
/// lost, and several are one signal.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ApplicationLifecycle {
    suspended: bool,
    low_memory_warnings: u64,
}

impl ApplicationLifecycle {
    pub const fn suspended(self) -> bool {
        self.suspended
    }

    pub fn set_suspended(&mut self, suspended: bool) {
        self.suspended = suspended;
    }

    /// Low-memory warnings since the application started.
    pub const fn low_memory_warnings(self) -> u64 {
        self.low_memory_warnings
    }

    pub fn warn_low_memory(&mut self) {
        self.low_memory_warnings = self.low_memory_warnings.wrapping_add(1);
    }
}

impl Resource for ApplicationLifecycle {}

/// An application-level event, raised once for the whole process rather than
/// per entity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ApplicationSignal {
    /// The application went from holding no focused window to holding one.
    FocusGained,
    /// The application's last focused window stopped being focused.
    FocusLost,
    /// The platform suspended the application.
    Suspended,
    /// The platform resumed the suspended application.
    Resumed,
    /// The platform warned that memory is low.
    LowMemory,
    /// Exit has been requested; the app is still live but is about to tear down.
    Quit,
}

/// ECS event emitted once when application exit is requested.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApplicationQuitEvent;

impl Event for ApplicationQuitEvent {}

/// ECS event emitted when the application transitions between focused and unfocused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ApplicationFocusEvent {
    pub focused: bool,
}

impl ApplicationFocusEvent {
    pub const fn new(focused: bool) -> Self {
        Self { focused }
    }
}

impl Event for ApplicationFocusEvent {}

/// ECS event emitted when the platform suspends or resumes the application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ApplicationSuspendEvent {
    pub suspended: bool,
}

impl ApplicationSuspendEvent {
    pub const fn new(suspended: bool) -> Self {
        Self { suspended }
    }
}

impl Event for ApplicationSuspendEvent {}

/// ECS event emitted when the platform warns that memory is low.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApplicationLowMemoryEvent;

impl Event for ApplicationLowMemoryEvent {}

/// Turns the level-triggered state above ([`ApplicationFocus`],
/// [`ApplicationLifecycle`], [`AppExit`]) into the edges an observer has not
/// seen yet.
///
/// Each scripting host owns one cursor, because each dispatches on its own
/// schedule and must not consume the other's edges. The cursor - not `AppExit` -
/// is what makes quit fire exactly once: `AppExit::request` is idempotent but
/// stays requested forever, so only a latch here can distinguish "exit was just
/// asked for" from "exit was asked for some frames ago".
///
/// A fresh cursor believes the application is unfocused and running, so the
/// first poll of a windowed app reports [`ApplicationSignal::FocusGained`] and
/// the first poll of a headless one reports nothing. It counts low-memory
/// warnings from its first poll: a warning sent before the observer existed is
/// not owed to it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ApplicationSignalCursor {
    focused: bool,
    suspended: bool,
    low_memory_warnings: Option<u64>,
    quit_delivered: bool,
}

impl ApplicationSignalCursor {
    pub const fn new() -> Self {
        Self {
            focused: false,
            suspended: false,
            low_memory_warnings: None,
            quit_delivered: false,
        }
    }

    /// The signals owed since the previous poll, in delivery order. Focus and
    /// suspension come in the order the platform gives them: an application
    /// loses focus before it is suspended and is resumed before it gains focus
    /// again. A low-memory warning comes next, and quit last, so an observer
    /// that learns the application is quitting has already been told about
    /// the focus loss that preceded it.
    pub fn poll(
        &mut self,
        focus: ApplicationFocus,
        lifecycle: ApplicationLifecycle,
        exit_requested: bool,
    ) -> [Option<ApplicationSignal>; 4] {
        let focused = focus.focused();
        let focus = (focused != self.focused).then(|| {
            self.focused = focused;
            if focused {
                ApplicationSignal::FocusGained
            } else {
                ApplicationSignal::FocusLost
            }
        });
        let suspended = lifecycle.suspended();
        let suspension = (suspended != self.suspended).then(|| {
            self.suspended = suspended;
            if suspended {
                ApplicationSignal::Suspended
            } else {
                ApplicationSignal::Resumed
            }
        });
        let [first, second] = if suspended {
            [focus, suspension]
        } else {
            [suspension, focus]
        };
        let warnings = lifecycle.low_memory_warnings();
        let low_memory = self
            .low_memory_warnings
            .replace(warnings)
            .is_some_and(|seen| seen != warnings)
            .then_some(ApplicationSignal::LowMemory);
        let quit = (exit_requested && !self.quit_delivered).then(|| {
            self.quit_delivered = true;
            ApplicationSignal::Quit
        });
        [first, second, low_memory, quit]
    }

    /// [`Self::poll`] against the world's own application state. A world with no
    /// [`ApplicationFocus`] never held focus, one with no [`ApplicationLifecycle`]
    /// is never suspended or warned, and one with no [`AppExit`] cannot be asked
    /// to exit.
    pub fn poll_world(&mut self, world: &World) -> [Option<ApplicationSignal>; 4] {
        let focus = world
            .get_resource::<ApplicationFocus>()
            .map_or_else(Default::default, |focus| *focus);
        let lifecycle = world
            .get_resource::<ApplicationLifecycle>()
            .map_or_else(Default::default, |lifecycle| *lifecycle);
        let exit_requested = world.get_resource::<AppExit>().is_some_and(|exit| exit.is_requested());
        self.poll(focus, lifecycle, exit_requested)
    }
}

#[derive(Default)]
pub(crate) struct AppEventSignalCursor(ApplicationSignalCursor);

impl Resource for AppEventSignalCursor {}

pub(crate) fn publish_signal_events(world: &mut World) {
    let focus = world
        .get_resource::<ApplicationFocus>()
        .map_or_else(Default::default, |focus| *focus);
    let lifecycle = world
        .get_resource::<ApplicationLifecycle>()
        .map_or_else(Default::default, |lifecycle| *lifecycle);
    let exit_requested = world.get_resource::<AppExit>().is_some_and(|exit| exit.is_requested());
    let signals = {
        let Some(mut cursor) = world.get_resource_mut::<AppEventSignalCursor>() else {
            return;
        };
        cursor.0.poll(focus, lifecycle, exit_requested)
    };
    for signal in signals.into_iter().flatten() {
        match signal {
            ApplicationSignal::FocusGained => world.send_event(ApplicationFocusEvent { focused: true }),
            ApplicationSignal::FocusLost => world.send_event(ApplicationFocusEvent { focused: false }),
            ApplicationSignal::Suspended => world.send_event(ApplicationSuspendEvent { suspended: true }),
            ApplicationSignal::Resumed => world.send_event(ApplicationSuspendEvent { suspended: false }),
            ApplicationSignal::LowMemory => world.send_event(ApplicationLowMemoryEvent),
            ApplicationSignal::Quit => world.send_event(ApplicationQuitEvent),
        }
        if let Some(mut queue) = world.get_resource_mut::<acacia_events::EngineEventQueue>() {
            use acacia_events::{EventDraft, EventId, EventPhase};
            let mut draft = match signal {
                ApplicationSignal::FocusGained => EventDraft::new(EventId::APP_FOCUS_GAINED, EventPhase::Start),
                ApplicationSignal::FocusLost => EventDraft::new(EventId::APP_FOCUS_LOST, EventPhase::End),
                ApplicationSignal::Suspended => EventDraft::new(EventId::APP_SUSPENDED, EventPhase::End),
                ApplicationSignal::Resumed => EventDraft::new(EventId::APP_RESUMED, EventPhase::Start),
                ApplicationSignal::LowMemory => EventDraft::new(EventId::APP_LOW_MEMORY, EventPhase::Start),
                ApplicationSignal::Quit => EventDraft::new(EventId::APP_QUIT, EventPhase::End),
            };
            // Zero for the signals that take the application out of the
            // foreground, one for the rest.
            draft.u32_0 = u32::from(!matches!(
                signal,
                ApplicationSignal::FocusLost | ApplicationSignal::Suspended
            ));
            queue.push(draft);
        }
    }
}

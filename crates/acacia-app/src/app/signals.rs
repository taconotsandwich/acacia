use acacia_ecs::{Resource, World};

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

/// An application-level event, raised once for the whole process rather than
/// per entity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ApplicationSignal {
    /// The application went from holding no focused window to holding one.
    FocusGained,
    /// The application's last focused window stopped being focused.
    FocusLost,
    /// Exit has been requested; the app is still live but is about to tear down.
    Quit,
}

/// Turns the level-triggered state above ([`ApplicationFocus`], [`AppExit`])
/// into the edges an observer has not seen yet.
///
/// Each scripting host owns one cursor, because each dispatches on its own
/// schedule and must not consume the other's edges. The cursor - not `AppExit` -
/// is what makes quit fire exactly once: `AppExit::request` is idempotent but
/// stays requested forever, so only a latch here can distinguish "exit was just
/// asked for" from "exit was asked for some frames ago".
///
/// A fresh cursor believes the application is unfocused, so the first poll of a
/// windowed app reports [`ApplicationSignal::FocusGained`] and the first poll of
/// a headless one reports nothing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ApplicationSignalCursor {
    focused: bool,
    quit_delivered: bool,
}

impl ApplicationSignalCursor {
    pub const fn new() -> Self {
        Self {
            focused: false,
            quit_delivered: false,
        }
    }

    /// The signals owed since the previous poll, in delivery order: the focus
    /// edge first, so an observer that learns the application is quitting has
    /// already been told about the focus loss that preceded it.
    pub fn poll(&mut self, focused: bool, exit_requested: bool) -> [Option<ApplicationSignal>; 2] {
        let focus = (focused != self.focused).then(|| {
            self.focused = focused;
            if focused {
                ApplicationSignal::FocusGained
            } else {
                ApplicationSignal::FocusLost
            }
        });
        let quit = (exit_requested && !self.quit_delivered).then(|| {
            self.quit_delivered = true;
            ApplicationSignal::Quit
        });
        [focus, quit]
    }

    /// [`Self::poll`] against the world's own application state. A world with no
    /// [`ApplicationFocus`] never held focus, and one with no [`AppExit`] cannot
    /// be asked to exit.
    pub fn poll_world(&mut self, world: &World) -> [Option<ApplicationSignal>; 2] {
        let focused = world
            .get_resource::<ApplicationFocus>()
            .is_some_and(|focus| focus.focused());
        let exit_requested = world
            .get_resource::<AppExit>()
            .is_some_and(|exit| exit.is_requested());
        self.poll(focused, exit_requested)
    }
}

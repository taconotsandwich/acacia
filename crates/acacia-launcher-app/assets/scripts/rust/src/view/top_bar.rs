//! The top bar: the Projects and Settings tabs, and the engine build the
//! launcher came from.

use super::View;
use crate::state::{LauncherState, Tab};

/// How many characters of the commit the top bar shows.
const SHORT_COMMIT: usize = 12;

pub(super) fn show(view: &mut View, state: &LauncherState) {
    for (tab, name, class) in [
        (Tab::Projects, "projects-tab", "projects-tab-class"),
        (Tab::Settings, "settings-tab", "settings-tab-class"),
    ] {
        view.flag(name, state.tab == tab);
        view.text(class, if state.tab == tab { "is-active" } else { "" });
    }
    let engine = &state.engine;
    view.text(
        "build-backend",
        acacia_launcher::config::graphics_backend_label(state.controller.graphics_backend()),
    );
    view.text("build-version", engine.version());
    view.text("build-commit", &engine.commit()[..SHORT_COMMIT]);
    view.flag("build-dirty", engine.is_dirty());
}

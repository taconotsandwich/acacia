//! The crate's one integration test binary.

#[cfg(feature = "import-worker-fixtures")]
mod control_parity;
mod game_view_custom;
mod game_view_persistence;
mod game_view_scale;
mod headless_panel_consumer;
mod hud_corpus_round_trip;
#[cfg(all(
    feature = "import-worker-fixtures",
    feature = "editor-package-acacia-rendering3d",
    feature = "editor-package-acacia-ui",
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-timeline",
    feature = "editor-package-acacia-navigation3d",
    feature = "test-support"
))]
mod ux_snapshots;
// The workflows open projects from the default 3D template, whose camera and
// light come from the 3D rendering package.
#[cfg(all(
    feature = "import-worker-fixtures",
    feature = "editor-package-acacia-rendering3d"
))]
mod workflows;

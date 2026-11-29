//! What the UI package adds to the World View: its plugin and paint
//! features, the documents its canvases load, canvas guides, element picking
//! and highlight, and the runtime canvases a Game View mirrors.

mod assets;
mod game_ui_hooks;
mod guides;
mod screen_camera_preview;
mod stages;
mod ui_hit_test;
mod ui_selection_highlight;
mod world_loading;

#[cfg(test)]
#[path = "tests/world_view/mod.rs"]
mod tests;

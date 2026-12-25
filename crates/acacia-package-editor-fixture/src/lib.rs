//! A package editor crate for the editor's tests. Its UI document and its
//! tool's icon load as `package://fixture-package/<path>` while a project
//! runs its editor, and its modules declare the extensions the editor's
//! tests drive through a linked package editor, each with the project files
//! it logs to and reads.

#![forbid(unsafe_code)]

use acacia_editor_rs::{EditorTool, editor_tool};

mod curve;
mod drawers;
mod gizmos;
mod hooks;
mod inspectors;
mod overlays;
mod pages;
mod palette;
mod previews;
mod probe;
mod processors;
mod record;
mod settings;
mod tools;
mod turret;
mod windows;

acacia_editor_rs::package_asset!("panel.html");
acacia_editor_rs::package_asset!("icons/stamp.png");

#[derive(Default)]
struct Stamp;

#[editor_tool(
    "fixture-package.stamp",
    name = "Stamp",
    icon = "package://fixture-package/icons/stamp.png"
)]
impl EditorTool for Stamp {}

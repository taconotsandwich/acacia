//! A package editor crate for the editor's tests. Its UI document and its
//! tool's icon load as `package://fixture-package/<path>` while a project
//! runs its editor.

#![forbid(unsafe_code)]

use acacia_editor_rs::{EditorTool, editor_tool};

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

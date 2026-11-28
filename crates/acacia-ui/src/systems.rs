mod input;
mod paint;

pub use input::{UiPointerCapture, ui_accessibility_action_system, ui_input_system};
pub use paint::ui_paint_system;

#[cfg(test)]
use acacia_ecs::World;

#[cfg(test)]
use acacia_ui_api::{UiActionPayloadData, UiEventId, UiEventPhase, UiPropertyId};

#[cfg(test)]
use acacia_ui_mount::action_stream::UiActionStream;

#[cfg(test)]
use acacia_ui_mount::mounted::MountedUiInstance;

#[cfg(test)]
use acacia_ui_mount::canvas::{CanvasScaleMode, CanvasScreenMatchMode};

#[cfg(test)]
use acacia_ui_mount::canvas_state::UiFontAssets;

#[cfg(test)]
use acacia_ui_mount::mounted::UiDocumentStore;

#[cfg(test)]
use acacia_loader::AssetServer;

#[cfg(test)]
use acacia_ui_layout::DirtyFlags;

#[cfg(test)]
use acacia_ui_paint::{
    BatchKind, ClipId, UiDrawList, UiOverlayDrawList, UiScreenCameraDrawList, UiTextInstance,
    UiWorldSpaceDrawList,
};

#[cfg(test)]
use acacia_ui_style::{Display, MediaEnvironment, TextAlign};

#[cfg(test)]
use acacia_ui_text::{FontSystem, GlyphAtlas};

#[cfg(test)]
use acacia_window::{PRIMARY_WINDOW_ID, WindowState};

#[cfg(test)]
use acacia_ui_mount::systems::style::resolve_styles_for_canvas;

#[cfg(test)]
use acacia_ui_mount::systems::transitions::tick_transitions_for_canvas;

#[cfg(test)]
use acacia_ui_mount::systems::*;
#[cfg(test)]
#[path = "tests/systems/frame/mod.rs"]
mod frame_tests;

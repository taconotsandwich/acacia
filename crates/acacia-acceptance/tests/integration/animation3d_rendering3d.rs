//! The Animation panel's 3D previews in the editor shell, which only a build
//! with the 3D renderer draws: a skeletal clip's pose, scrubbed through the
//! runtime sampler, and an inverse kinematics target dragged in the asset
//! preview.

use acacia_app::App;
use acacia_editor_host::session_thread::SessionThread;
use acacia_ui_mount::UiDocumentStore;

use crate::editor_driver::{fixture_from, run_until_idle};
use crate::graph_animation3d::AnimationHooks;
use crate::graph_animation3d::support::{
    center, click_at, item, pointer_frame, rect, show, viewport,
};
use crate::rig;

mod clip;
mod ik;

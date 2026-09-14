use super::*;
use acacia_editor::state::{AnimationKeyView, AnimationLaneView, AnimationPanelView};
use acacia_profiler::{PhaseTimings, SpanRecord, SystemTiming};
use slint::Model;
use std::time::Duration;

mod animation;
mod asset_rows;
mod hint_dispatch;
mod models_and_status;
mod profiler;
mod ui_documents;

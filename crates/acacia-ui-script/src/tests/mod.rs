// -----------------------------------------------------------------------
// The script-facing presentation surface, without input or paint
//
// A test that runs the whole frame a script is scheduled in reaches input
// and paint, so it lives with the frame harness. These drive the queue,
// the arena, the script passes over mounted canvases, direct execution and
// the proxy by hand, and reach neither. The helpers both sides use are
// here.
// -----------------------------------------------------------------------

use std::mem::MaybeUninit;

use acacia_app::{FrameDemand, FrameRenderMode, FrameUpdateMode, FrameWork};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_events::{
    BATCH_STATUS_INSUFFICIENT_BUFFER, EngineEventQueue, EventBlock, EventDrainQuery, FfiEngineEvent,
    FfiEngineEventBatchInfo,
};
use acacia_ui_api::{
    AbiType, UIActionBatch, UIActionCursor, UIActionModifiers, UIActionPayload, UIActionPayloadData, UIBindingId,
    UIBindingUpdate, UICollectionChange, UICollectionChangeData, UICollectionFieldId, UICollectionFieldValue,
    UICollectionId, UICollectionKey, UICollectionRecord, UICommandCanvas, UICommandError, UICommandFindElement,
    UICommandId, UICommandResultValueData, UICommandTargetProperty, UICommandTargetValue, UIDirectResult,
    UIDocumentInstanceId, UIElementId, UIEventId, UIEventPhase, UIFocusDirection, UIMessage, UIPresentationCommandData,
    UIPropertyId, UIPropertyValue, UIPropertyValueData, UIScrollAlignment, UIStateId, UIStringRef, UITextRange,
    UIValueData,
};
use acacia_ui_mount::UIActionQueueExt;
use acacia_ui_mount::mounted::UIDocumentStore;
use acacia_ui_mount::systems::canvas_sync::{UICanvasBuildConfig, build_canvas_state_from_doc};
use acacia_ui_mount::{CanvasScaleMode, CanvasScreenMatchMode, RenderMode};
use acacia_window::{PRIMARY_WINDOW_ID, WindowId, WindowState};

use super::*;
use crate::test_support::*;

include!("world.rs");
include!("queue.rs");
include!("arena.rs");
include!("commands.rs");
include!("snapshot.rs");
include!("direct.rs");
include!("actions.rs");
include!("proxy.rs");

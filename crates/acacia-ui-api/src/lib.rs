//! Language-neutral UI identities, values, actions, commands, and snapshots.
//!
//! This crate is the single source for every type that crosses a UI language
//! boundary. It owns no renderer, no platform backend, and no document model:
//! it describes the bytes that C#, direct Rust, and Rust scripts all exchange
//! with the running UI, and the codecs that validate them.
//!
//! Three rules hold for everything here.
//!
//! * Layout is explicit. Every ABI record is `#[repr(C)]` with concretely
//!   typed fields of explicit integer width, and its field offsets are read
//!   back from the compiler, so a declaration and the manifest describing it
//!   cannot drift apart.
//! * Nothing is implicit. Optionality is a named record, a union is a
//!   discriminant beside a fixed payload block, and a list or string is an
//!   offset into the owning message arena. No ABI record contains a pointer,
//!   a Rust enum layout, or a platform-sized integer.
//! * Decoding validates. Unknown discriminants, invalid ranges, non-finite
//!   numbers, invalid UTF-8, non-zero reserved bytes, and payload-kind
//!   mismatches are rejected before a caller ever sees the record.

#![forbid(unsafe_code)]

pub mod abi;

pub mod action;
pub mod arena;
pub mod audio_cue;
pub mod authoring;
pub mod binding;
pub mod command;
pub mod geometry;
pub mod ids;
pub mod input;
pub mod input_port;
pub mod listener;
pub mod manifest;
pub mod message;
pub mod motion;
pub mod navigation;
pub mod option;
pub mod presentation;
mod property;
pub mod snapshot;
pub mod style;
pub mod value;

pub use abi::{
    AbiConstraint, AbiEnum, AbiError, AbiFieldDesc, AbiId, AbiMask, AbiRecord, AbiType, AbiUnion, AbiVariantDesc,
    UI_ABI_SCHEMA_VERSION, UiBool, UiBool8, UiExtent, UiReserved32, UiUnitScalar,
};
pub use action::{
    UI_EVENT_NAMES, UI_EVENT_TABLE, UiActionBatch, UiActionCommand, UiActionCursorOverrun, UiActionDrag, UiActionEvent,
    UiActionMount, UiActionPayload, UiActionPayloadData, UiActionPayloadKind, UiActionPinch, UiActionPopup,
    UiActionReadError, UiActionReadErrorData, UiActionReadErrorKind, UiActionScroll, UiActionWheel, UiDispatchPhase,
    UiEventId, UiEventKey, UiEventNameRow, UiEventPhase, UiEventRow, UiEventSet,
};
pub use arena::{UiSliceRef, UiStringRef};
pub use authoring::{
    UiAuthoringDigest, UiAuthoringEntry, UiAuthoringEntryId, UiAuthoringEntryKind, UiAuthoringFragment,
    UiAuthoringManifest, UiAuthoringMergeError, UiAuthoringObligation, UiAuthoringPackage, merge_authoring_fragments,
};
pub use binding::{
    UiBindingReadback, UiBindingUpdate, UiCollectionChange, UiCollectionChangeData, UiCollectionChangeKind,
    UiCollectionFieldValue, UiCollectionInsert, UiCollectionMove, UiCollectionRecord, UiCollectionUpdate,
    UiCustomStateEntry,
};
pub use command::{
    UiCommandBinding, UiCommandBindingUpdates, UiCommandBindingValue, UiCommandCanvas, UiCommandCollection,
    UiCommandCollectionChanges, UiCommandCollectionFocus, UiCommandCollectionRecords, UiCommandDrawList,
    UiCommandError, UiCommandFindAll, UiCommandFindElement, UiCommandFindItem, UiCommandHitTest, UiCommandListener,
    UiCommandListenerId, UiCommandPopupAnchor, UiCommandResult, UiCommandResultValue, UiCommandResultValueData,
    UiCommandResultValueKind, UiCommandSequence, UiCommandStateName, UiCommandTarget, UiCommandTargetClass,
    UiCommandTargetProperty, UiCommandTargetScroll, UiCommandTargetState, UiCommandTargetStateFlag,
    UiCommandTargetText, UiCommandTargetValue, UiCommandTreeKey, UiCommandTreeKeyFlag, UiCommandWindow,
    UiCommandWindowDirection, UiDirectResult, UiDrawKind, UiDrawRecord, UiPresentationCommand,
    UiPresentationCommandData, UiPresentationCommandKind, UiPresentationCommands,
};
pub use geometry::{UiElementRect, UiHitTestResult};
pub use ids::{
    UiActionCursor, UiActionId, UiBindingId, UiCollectionFieldId, UiCollectionId, UiCommandId, UiDocumentInstanceId,
    UiElementId, UiKeywordId, UiListenerId, UiPointerId, UiPropertyId, UiStateId,
};
pub use input::{
    UiActionModifiers, UiCursorIcon, UiPointerButton, UiPointerButtons, UiPointerFacts, UiPointerType, UiWheelDeltaMode,
};
#[cfg(feature = "ecs")]
pub use listener::{UiDispatchOutcome, UiListenerCall, UiListenerHost, UiListenerHosts};
pub use listener::{UiListenerHostKind, UiListenerOptions};
pub use message::{
    UI_ABI_MAX_ACTION_COUNT, UI_ABI_MAX_ARENA_BYTES, UI_ABI_MAX_COMMAND_COUNT, UI_ABI_MAX_LIST_COUNT,
    UI_ABI_MAX_MESSAGE_BYTES, UI_ABI_MESSAGE_ALIGN, UiAbiMessageHeader, UiMessage, UiMessageRootKind, UiMessageWriter,
};
pub use navigation::{
    SELECTION_MODE_ATTRIBUTE, UiFocusDirection, UiPopupAlignment, UiPopupPlacement, UiPopupReason, UiPopupSide,
    UiScrollAlignment, UiSelectionMode,
};
pub use option::{
    UiOptionActionReadError, UiOptionCollectionKey, UiOptionCommandError, UiOptionElementId, UiOptionElementRect,
    UiOptionI64, UiOptionLengthPercentage, UiOptionValue,
};
pub use property::{STATE_PROPERTIES, UiPropertyAccess, UiStateProperty};
pub use snapshot::{UiElementSnapshot, UiPresentationSnapshot};
pub use style::{
    UiAngle, UiBackgroundRepeatStyle, UiBlendMode, UiClipCircle, UiClipEllipse, UiClipInset, UiClipPath,
    UiClipPathData, UiClipPathKind, UiClipPolygon, UiCornerRadii, UiDropShadow, UiDuration, UiEase, UiEdgeSizes,
    UiFillRule, UiFilterItem, UiFilterItemData, UiFilterItemKind, UiFilterList, UiGradient, UiGradientConic,
    UiGradientGeometry, UiGradientGeometryData, UiGradientKind, UiGradientRadial, UiGradientStop, UiImageSampler,
    UiLengthPercentage, UiLengthPercentageUnit, UiObjectFit, UiPosition2, UiPropertyValue, UiPropertyValueData,
    UiPropertyValueKind, UiRadialGradientShape, UiRange, UiShadow, UiTrack, UiTrackKind, UiTrackRepeat,
    UiTrackRepeatData, UiTrackRepeatKind, UiTransformList, UiTransformMatrix3d, UiTransformOp, UiTransformOpData,
    UiTransformOpKind, UiTransformRotation3d, UiTransformScale, UiTransformScale3d,
};
pub use value::{UiCollectionKey, UiCollectionKeyKind, UiValue, UiValueData, UiValueKind};

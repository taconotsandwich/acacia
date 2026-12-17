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
    AbiConstraint, AbiDecodeError, AbiEnum, AbiFieldDesc, AbiId, AbiMask, AbiRecord, AbiType, AbiUnion, AbiVariantDesc,
    UI_ABI_SCHEMA_VERSION, UIBool, UIBool8, UIExtent, UIReserved32, UIUnitScalar,
};
pub use action::{
    UI_EVENT_NAMES, UI_EVENT_TABLE, UIActionBatch, UIActionCommand, UIActionCursorOverrun, UIActionDrag, UIActionEvent,
    UIActionMount, UIActionPayload, UIActionPayloadData, UIActionPayloadKind, UIActionPinch, UIActionPopup,
    UIActionReadError, UIActionReadErrorData, UIActionReadErrorKind, UIActionScroll, UIActionWheel, UIDispatchPhase,
    UIEventId, UIEventKey, UIEventNameRow, UIEventPhase, UIEventRow, UIEventSet,
};
pub use arena::{UISliceRef, UIStringRef};
pub use authoring::{
    UIAuthoringDigest, UIAuthoringEntry, UIAuthoringEntryId, UIAuthoringEntryKind, UIAuthoringFragment,
    UIAuthoringManifest, UIAuthoringMergeError, UIAuthoringObligation, UIAuthoringPackage, merge_authoring_fragments,
};
pub use binding::{
    UIBindingReadback, UIBindingUpdate, UICollectionChange, UICollectionChangeData, UICollectionChangeKind,
    UICollectionFieldValue, UICollectionInsert, UICollectionMove, UICollectionRecord, UICollectionUpdate,
    UICustomStateEntry,
};
pub use command::{
    UICommandBinding, UICommandBindingUpdates, UICommandBindingValue, UICommandCanvas, UICommandCollection,
    UICommandCollectionChanges, UICommandCollectionFocus, UICommandCollectionRecords, UICommandDrawList,
    UICommandError, UICommandFindAll, UICommandFindElement, UICommandFindItem, UICommandHitTest, UICommandListener,
    UICommandListenerId, UICommandPopupAnchor, UICommandResult, UICommandResultValue, UICommandResultValueData,
    UICommandResultValueKind, UICommandStateName, UICommandTarget, UICommandTargetClass, UICommandTargetProperty,
    UICommandTargetScroll, UICommandTargetState, UICommandTargetStateFlag, UICommandTargetText, UICommandTargetValue,
    UICommandTreeKey, UICommandTreeKeyFlag, UICommandWindow, UICommandWindowDirection, UIDirectResult, UIDrawKind,
    UIDrawRecord, UIPresentationCommand, UIPresentationCommandData, UIPresentationCommandKind, UIPresentationCommands,
};
pub use geometry::{UIElementRect, UIPresentationHit};
pub use ids::{
    UIActionCursor, UIActionId, UIBindingId, UICollectionFieldId, UICollectionId, UICommandId, UIDocumentInstanceId,
    UIElementId, UIKeywordId, UIListenerId, UIPointerId, UIPropertyId, UIStateId,
};
pub use input::{
    UIActionModifiers, UICursorIcon, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerType, UIWheelDeltaMode,
};
#[cfg(feature = "ecs")]
pub use listener::{UIDispatchOutcome, UIListenerCall, UIListenerHost, UIListenerHosts};
pub use listener::{UIListenerHostKind, UIListenerOptions};
pub use message::{
    UI_ABI_MAX_ACTION_COUNT, UI_ABI_MAX_ARENA_BYTES, UI_ABI_MAX_COMMAND_COUNT, UI_ABI_MAX_LIST_COUNT,
    UI_ABI_MAX_MESSAGE_BYTES, UI_ABI_MESSAGE_ALIGN, UIAbiMessageHeader, UIMessage, UIMessageRootKind, UIMessageWriter,
};
pub use navigation::{
    SELECTION_MODE_ATTRIBUTE, UIFocusDirection, UIPopupAlignment, UIPopupPlacement, UIPopupReason, UIPopupSide,
    UIScrollAlignment, UISelectionMode,
};
pub use option::{
    UIOptionActionReadError, UIOptionCollectionKey, UIOptionCommandError, UIOptionElementId, UIOptionElementRect,
    UIOptionI64, UIOptionLengthPercentage, UIOptionValue,
};
pub use property::{STATE_PROPERTIES, UIPropertyAccess, UIStateProperty};
pub use snapshot::{UIElementSnapshot, UIPresentationSnapshot};
pub use style::{
    UIAngle, UIBackgroundRepeatStyle, UIBlendMode, UIClipCircle, UIClipEllipse, UIClipInset, UIClipPath,
    UIClipPathData, UIClipPathKind, UIClipPolygon, UICornerRadii, UIDropShadow, UIDuration, UIEase, UIEdgeSizes,
    UIFillRule, UIFilterItem, UIFilterItemData, UIFilterItemKind, UIFilterList, UIGradient, UIGradientConic,
    UIGradientGeometry, UIGradientGeometryData, UIGradientKind, UIGradientRadial, UIGradientStop, UIImageSampler,
    UILengthPercentage, UILengthPercentageUnit, UIObjectFit, UIPosition2, UIPropertyValue, UIPropertyValueData,
    UIPropertyValueKind, UIRadialGradientShape, UIShadow, UITextRange, UITrack, UITrackKind, UITrackRepeat,
    UITrackRepeatData, UITrackRepeatKind, UITransformList, UITransformMatrix3d, UITransformOp, UITransformOpData,
    UITransformOpKind, UITransformRotation3d, UITransformScale, UITransformScale3d,
};
pub use value::{UICollectionKey, UICollectionKeyKind, UIValue, UIValueData, UIValueKind};

pub mod script;

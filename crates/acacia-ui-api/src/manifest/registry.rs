//! The ordered list of every named type in the ABI manifest.
//!
//! One entry per declared wire type, in declaration order: the module order of
//! the crate, and inside a module the order the types are declared in. A
//! tagged union contributes its discriminant enum immediately before itself,
//! matching the way `abi_union!` expands.
//!
//! Adding a wire type means adding it here. A unit test scans the crate for
//! declaration sites and fails when one is missing from this list.

use super::{enumeration, identifier, mask, primitive, record, reference, union_of, AbiTypeDesc};
use crate::{
    UiAbiMessageHeader, UiActionBatch, UiActionCommand, UiActionCursor, UiActionCursorOverrun,
    UiActionDrag, UiActionEvent, UiActionId, UiActionKind, UiActionModifiers, UiActionMount,
    UiActionPayload, UiActionPayloadKind, UiActionPinch, UiActionPopupClosed, UiActionPopupOpened,
    UiActionReadError, UiActionReadErrorKind, UiActionScroll, UiActionSelection, UiAngle,
    UiBindingId, UiBindingReadback, UiBindingUpdate, UiClipCircle, UiClipEllipse, UiClipInset,
    UiClipPath, UiClipPathKind, UiClipPolygon, UiCollectionChange, UiCollectionChangeKind,
    UiCollectionFieldId, UiCollectionFieldValue, UiCollectionId, UiCollectionInsert,
    UiCollectionKey, UiCollectionKeyKind, UiCollectionMove, UiCollectionRecord, UiCollectionUpdate,
    UiCommandBinding, UiCommandBindingUpdates, UiCommandBindingValue, UiCommandCollectionChanges,
    UiCommandCollectionFocus, UiCommandCollectionRecords, UiCommandError, UiCommandHitTest,
    UiCommandId, UiCommandPopupAnchor, UiCommandResult, UiCommandResultValue,
    UiCommandResultValueKind, UiCommandTarget, UiCommandTargetClass, UiCommandTargetFlag,
    UiCommandTargetIndex, UiCommandTargetKey, UiCommandTargetKeys, UiCommandTargetNumber,
    UiCommandTargetProperty, UiCommandTargetScroll, UiCommandTargetState, UiCommandTargetStateFlag,
    UiCommandTargetStyle, UiCommandTargetText, UiCommandTreeKey, UiCommandTreeKeyFlag,
    UiCommandWindow, UiCommandWindowDirection, UiCornerRadii, UiCubicBezier, UiCustomStateEntry,
    UiDirectResult, UiDocumentInstanceId, UiDuration, UiEdgeSizes, UiElementId, UiElementRect,
    UiElementSnapshot, UiFillRule, UiFilterItem, UiFilterItemKind, UiFilterList, UiFocusDirection,
    UiGradient, UiGradientGeometry, UiGradientKind, UiGradientRadial, UiGradientStop,
    UiHitTestResult, UiKeywordId, UiLengthPercentage, UiLengthPercentageUnit, UiMessageRootKind,
    UiOptionActionReadError, UiOptionCollectionKey, UiOptionCommandError, UiOptionElementId,
    UiOptionElementRect, UiOptionI64, UiOptionLengthPercentage, UiOptionValue, UiPointerButton,
    UiPointerButtons, UiPointerFacts, UiPointerId, UiPointerType, UiPopupAlignment,
    UiPopupCloseReason, UiPopupOpenReason, UiPopupPlacement, UiPopupSide, UiPosition2,
    UiPresentationCommand, UiPresentationCommandKind, UiPresentationCommands,
    UiPresentationSnapshot, UiPropertyId, UiRadialGradientShape, UiScrollAlignment,
    UiSelectionMode, UiShadow, UiSliceRef, UiStateId, UiStepPosition, UiSteps, UiStringRef,
    UiStyleValue, UiStyleValueKind, UiTimingFunction, UiTimingFunctionKind, UiTrack, UiTrackKind,
    UiTrackRepeat, UiTrackRepeatKind, UiTransformList, UiTransformOp, UiTransformOpKind,
    UiTransformScale, UiValue, UiValueKind,
};
use crate::{
    UiCommandCanvas, UiCommandCollection, UiCommandFindElement, UiCommandFindItem,
    UiCommandStateName,
};

/// Every named type in the ABI, in manifest order.
pub fn types() -> Vec<AbiTypeDesc> {
    let mut entries = Vec::with_capacity(150);

    // Scalars of one explicit width. A constrained newtype such as UiBool or
    // UiExtent is not a separate wire type: it names one of these widths and
    // adds a constraint to the field that holds it.
    entries.push(primitive::<u8>());
    entries.push(primitive::<u16>());
    entries.push(primitive::<u32>());
    entries.push(primitive::<i32>());
    entries.push(primitive::<u64>());
    entries.push(primitive::<i64>());
    entries.push(primitive::<f32>());
    entries.push(primitive::<f64>());
    entries.push(primitive::<[f32; 4]>());
    entries.push(primitive::<[u8; 16]>());

    // Arena references. Every string and list in this ABI is an offset into the
    // owning message arena, never a pointer.
    entries.push(reference::<UiStringRef>());
    entries.push(reference::<UiSliceRef<UiStringRef>>());

    // src/ids.rs
    entries.push(identifier::<UiPropertyId>());
    entries.push(identifier::<UiKeywordId>());
    entries.push(identifier::<UiActionId>());
    entries.push(identifier::<UiStateId>());
    entries.push(identifier::<UiBindingId>());
    entries.push(identifier::<UiCollectionId>());
    entries.push(identifier::<UiCollectionFieldId>());
    entries.push(identifier::<UiDocumentInstanceId>());
    entries.push(identifier::<UiPointerId>());
    entries.push(identifier::<UiCommandId>());
    entries.push(identifier::<UiActionCursor>());
    entries.push(record::<UiElementId>());

    // src/geometry.rs
    entries.push(record::<UiElementRect>());
    entries.push(record::<UiHitTestResult>());

    // src/value.rs
    entries.push(enumeration::<UiCollectionKeyKind>());
    entries.push(record::<UiCollectionKey>());
    entries.push(enumeration::<UiValueKind>());
    entries.push(union_of::<UiValue>());

    // src/input.rs
    entries.push(enumeration::<UiPointerType>());
    entries.push(enumeration::<UiPointerButton>());
    entries.push(mask::<UiPointerButtons>());
    entries.push(mask::<UiActionModifiers>());
    entries.push(record::<UiPointerFacts>());

    // src/navigation.rs
    entries.push(enumeration::<UiFocusDirection>());
    entries.push(enumeration::<UiScrollAlignment>());
    entries.push(enumeration::<UiSelectionMode>());
    entries.push(enumeration::<UiPopupSide>());
    entries.push(enumeration::<UiPopupAlignment>());
    entries.push(record::<UiPopupPlacement>());
    entries.push(enumeration::<UiPopupOpenReason>());
    entries.push(enumeration::<UiPopupCloseReason>());

    // src/style/units.rs
    entries.push(enumeration::<UiLengthPercentageUnit>());
    entries.push(record::<UiLengthPercentage>());
    entries.push(record::<UiAngle>());
    entries.push(record::<UiDuration>());
    entries.push(record::<UiPosition2>());
    entries.push(record::<UiEdgeSizes>());
    entries.push(record::<UiCornerRadii>());

    // src/style/paint.rs
    entries.push(record::<UiShadow>());
    entries.push(enumeration::<UiRadialGradientShape>());
    entries.push(record::<UiGradientRadial>());
    entries.push(enumeration::<UiGradientKind>());
    entries.push(union_of::<UiGradientGeometry>());
    entries.push(record::<UiGradientStop>());
    entries.push(record::<UiGradient>());
    entries.push(enumeration::<UiFillRule>());
    entries.push(record::<UiClipInset>());
    entries.push(record::<UiClipCircle>());
    entries.push(record::<UiClipEllipse>());
    entries.push(record::<UiClipPolygon>());
    entries.push(enumeration::<UiClipPathKind>());
    entries.push(union_of::<UiClipPath>());

    // src/style/effect.rs
    entries.push(record::<UiTransformScale>());
    entries.push(enumeration::<UiTransformOpKind>());
    entries.push(union_of::<UiTransformOp>());
    entries.push(record::<UiTransformList>());
    entries.push(enumeration::<UiFilterItemKind>());
    entries.push(union_of::<UiFilterItem>());
    entries.push(record::<UiFilterList>());
    entries.push(enumeration::<UiStepPosition>());
    entries.push(record::<UiCubicBezier>());
    entries.push(record::<UiSteps>());
    entries.push(enumeration::<UiTimingFunctionKind>());
    entries.push(union_of::<UiTimingFunction>());

    // src/style/track.rs
    entries.push(enumeration::<UiTrackRepeatKind>());
    entries.push(union_of::<UiTrackRepeat>());
    entries.push(enumeration::<UiTrackKind>());
    entries.push(record::<UiTrack>());

    // src/style/value.rs
    entries.push(enumeration::<UiStyleValueKind>());
    entries.push(union_of::<UiStyleValue>());

    // src/option.rs
    entries.push(record::<UiOptionI64>());
    entries.push(record::<UiOptionElementId>());
    entries.push(record::<UiOptionElementRect>());
    entries.push(record::<UiOptionCollectionKey>());
    entries.push(record::<UiOptionLengthPercentage>());
    entries.push(record::<UiOptionValue>());
    entries.push(record::<UiOptionCommandError>());
    entries.push(record::<UiOptionActionReadError>());

    // src/binding.rs
    entries.push(record::<UiBindingUpdate>());
    entries.push(record::<UiBindingReadback>());
    entries.push(record::<UiCustomStateEntry>());
    entries.push(record::<UiCollectionFieldValue>());
    entries.push(record::<UiCollectionRecord>());
    entries.push(record::<UiCollectionInsert>());
    entries.push(record::<UiCollectionUpdate>());
    entries.push(record::<UiCollectionMove>());
    entries.push(enumeration::<UiCollectionChangeKind>());
    entries.push(union_of::<UiCollectionChange>());

    // src/action/payload.rs
    entries.push(record::<UiActionMount>());
    entries.push(record::<UiActionScroll>());
    entries.push(record::<UiActionPinch>());
    entries.push(record::<UiActionSelection>());
    entries.push(record::<UiActionCommand>());
    entries.push(record::<UiActionDrag>());
    entries.push(record::<UiActionPopupOpened>());
    entries.push(record::<UiActionPopupClosed>());
    entries.push(enumeration::<UiActionPayloadKind>());
    entries.push(union_of::<UiActionPayload>());

    // src/action.rs
    entries.push(enumeration::<UiActionKind>());
    entries.push(record::<UiActionEvent>());
    entries.push(record::<UiActionCursorOverrun>());
    entries.push(enumeration::<UiActionReadErrorKind>());
    entries.push(union_of::<UiActionReadError>());
    entries.push(record::<UiActionBatch>());

    // src/command/manifest.rs
    entries.push(record::<UiCommandCanvas>());
    entries.push(record::<UiCommandFindElement>());
    entries.push(record::<UiCommandFindItem>());
    entries.push(record::<UiCommandCollection>());
    entries.push(record::<UiCommandStateName>());
    entries.push(record::<UiCommandTarget>());
    entries.push(record::<UiCommandTargetText>());
    entries.push(record::<UiCommandTargetNumber>());
    entries.push(record::<UiCommandTargetFlag>());
    entries.push(record::<UiCommandTargetIndex>());
    entries.push(record::<UiCommandTargetKey>());
    entries.push(record::<UiCommandTargetKeys>());
    entries.push(record::<UiCommandTargetState>());
    entries.push(record::<UiCommandTargetStateFlag>());
    entries.push(record::<UiCommandTargetClass>());
    entries.push(record::<UiCommandTargetStyle>());
    entries.push(record::<UiCommandTargetProperty>());
    entries.push(record::<UiCommandWindow>());
    entries.push(record::<UiCommandWindowDirection>());
    entries.push(record::<UiCommandTargetScroll>());
    entries.push(record::<UiCommandPopupAnchor>());
    entries.push(record::<UiCommandBindingValue>());
    entries.push(record::<UiCommandBinding>());
    entries.push(record::<UiCommandBindingUpdates>());
    entries.push(record::<UiCommandCollectionRecords>());
    entries.push(record::<UiCommandCollectionChanges>());
    entries.push(record::<UiCommandHitTest>());
    entries.push(record::<UiCommandCollectionFocus>());
    entries.push(record::<UiCommandTreeKey>());
    entries.push(record::<UiCommandTreeKeyFlag>());
    entries.push(enumeration::<UiPresentationCommandKind>());
    entries.push(union_of::<UiPresentationCommand>());

    // src/command.rs
    entries.push(enumeration::<UiCommandError>());
    entries.push(enumeration::<UiCommandResultValueKind>());
    entries.push(union_of::<UiCommandResultValue>());
    entries.push(record::<UiCommandResult>());
    entries.push(record::<UiPresentationCommands>());
    entries.push(record::<UiDirectResult>());

    // src/snapshot.rs
    entries.push(record::<UiElementSnapshot>());
    entries.push(record::<UiPresentationSnapshot>());

    // src/message.rs
    entries.push(enumeration::<UiMessageRootKind>());
    entries.push(record::<UiAbiMessageHeader>());

    entries
}

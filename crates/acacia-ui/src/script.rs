//! Curated script-facing UI API (re-exported as `acacia::ui`).

pub use acacia_ui_api::UIDrawKind;
pub use acacia_ui_api::script::{
    CommandEvent, DomRect, DragEvent, FocusEvent, InputEvent, KeyboardEvent, PointerEvent, ToggleEvent, UIActionId,
    UIActionModifiers, UIBindingId, UIBindingWrite, UICollectionChange, UICollectionField, UICollectionFieldId,
    UICollectionId, UICollectionKey, UICollectionRecord, UICommandError, UIDispatchPhase, UIDocumentInstanceId,
    UIEvent, UIFillRule, UIFocusDirection, UILengthPercentage, UILengthPercentageUnit, UIListener, UIListenerId,
    UIListenerOptions, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType, UIPopupReason,
    UIPosition2, UIPropertyId, UIScrollAlignment, UIStateId, UITextRange, UIValue, UIValueKind, UIWheelDeltaMode,
    WheelEvent,
};
pub use acacia_ui_core::script::CascadingStyleSheets;
pub use acacia_ui_mount::script::{
    CanvasFrameMode, CanvasScaleMode, CanvasScreenMatchMode, CheckVisibilityOptions, CssStyleDeclaration, Document,
    DomTokenList, Element, RenderMode, UICanvas, UICanvasMount, UIDrawItem, UIImage, UIMediaPreferences,
    UIMediaPreferencesError, UIWorldPlacement,
};

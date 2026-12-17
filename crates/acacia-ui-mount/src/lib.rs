#![forbid(unsafe_code)]

pub mod action_events;
pub mod audio_cue;
pub mod canvas;
pub mod canvas_state;
pub mod containers;
pub mod element_image;
pub mod extension;
pub mod geometry_cache;
pub mod inspection;
pub mod motion;
pub mod mounted;
pub mod packages;
pub mod popup;
pub mod presentation;
pub mod screen_flow;
pub mod semantics;
pub mod snapshot;
pub mod systems;
pub mod text_renderer;
pub use acacia_core::ClockId;
pub use text_renderer::TextRenderer;

pub use acacia_ui_api::UI_ABI_MAX_MESSAGE_BYTES;
pub use acacia_ui_api::{
    AbiType, UIActionBatch, UIActionCommand, UIActionCursor, UIActionCursorOverrun, UIActionEvent, UIActionId,
    UIActionModifiers, UIActionMount, UIActionPayload, UIActionPayloadData, UIActionReadError, UIActionReadErrorData,
    UIActionScroll, UIBindingId, UICollectionFieldId, UICollectionId, UICommandError, UIDrawKind, UIElementId,
    UIElementRect, UIEventId, UIEventKey, UIEventPhase, UIFillRule, UIFocusDirection, UIMessage, UIOptionElementId,
    UIOptionValue, UIPointerButton, UIPointerButtons, UIPointerFacts, UIPointerId, UIPointerType, UIPresentationHit,
    UIPropertyId, UIPropertyValue, UIPropertyValueData, UIPropertyValueKind, UIScrollAlignment, UISelectionMode,
    UIStateId, UIUnitScalar, UIValue, UIValueData,
};
pub use acacia_ui_core::{
    CascadingStyleSheets, CompiledBindingKind, CompiledBindingTarget, CompiledUIDocument, CompiledUIDocumentLoader,
    CssLoader, DomNode, DomNodeKind, DomTree, PseudoState,
};
use acacia_ui_core::{css_loader, dom};
pub use acacia_ui_style::{
    AudioCue, AudioCueSlot, AudioCues, ColorScheme, HoverKind, MediaEnvironment, PointerPrecision, custom_state_id,
    custom_state_name, intern_custom_state,
};
pub use action_events::{
    UI_ACTION_FRAME_ARENA_BYTES, UI_RETAINED_ACTION_FRAMES, UIActionQueueExt, UIActionRecord, UIActionSink,
    UIActionSource, UIActionWindow,
};
pub use audio_cue::ui_audio_cue_system;
pub use canvas::{
    CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UICanvasMount, UICanvasMountRefusal,
    register_canvas_components, set_canvas_mount,
};
pub use canvas_state::{UIDebugHighlight, UIDocumentAssets};
pub use element_image::{
    UIElementImage, UIElementImageRefusal, UIElementImages, set_element_image, ui_element_image_pump,
    ui_element_image_system,
};
pub use extension::{
    UIExtensionAttachments, UIExtensionElement, UIExtensionElements, UIExtensionFrame, UIExtensionRefusal,
    UIMountedExtension, UIMountedExtensions, ui_extension_system,
};
pub use mounted::{
    MountedDom, MountedNode, MountedSelection, MountedUIInstance, UICollectionChange, UICollectionRecord,
    UIDocumentStore, UIHandleRefusal, UISelectionKey,
};
pub use packages::{UIPackageDescriptor, UIPackageRefusal, UIPackageRegistry};
pub use popup::{
    OpenPopup, PlacedPopup, TooltipHover, UIPopupAnchor, UIPopupBehavior, UIPopupLayer, UIPopupTag, place_popup,
};
pub use presentation::{
    DRAW_ELEMENT, UIBindingValue, UIBindingWrite, UIDrawItem, action_id_for_node, apply_presentation_bindings,
    apply_presentation_collection_diff, clear_presentation_focus, move_presentation_focus, presentation_binding,
    presentation_checked, presentation_collection, presentation_draw_list, presentation_element_rect,
    presentation_enabled, presentation_focus_within, presentation_hit_test_window, presentation_number,
    presentation_selected_index, presentation_selected_key, presentation_selected_keys, presentation_state,
    presentation_text, presentation_text_selection, presentation_tree_expanded, presentation_value_as_number,
    presentation_visible, replace_presentation_collection, replace_presentation_draw_list, set_presentation_binding,
    set_presentation_checked, set_presentation_class, set_presentation_enabled, set_presentation_number,
    set_presentation_selected_index, set_presentation_selected_key, set_presentation_selected_keys,
    set_presentation_state, set_presentation_text, set_presentation_text_ranges, set_presentation_text_selection,
    set_presentation_tree_expanded, set_presentation_value_as_number, set_presentation_visible,
    try_presentation_close_popup, try_presentation_collection_focus, try_presentation_focus,
    try_presentation_open_modal, try_presentation_open_popup, try_presentation_replace_selection,
    try_presentation_scroll_into_view,
};
pub use semantics::{
    UISemanticActions, UISemanticNode, UISemanticRole, UISemanticState, UISemanticTree, UISemanticValue,
};
pub use systems::{
    UIFocusModality, UIFocusScopeFrame, UIFocusScopeKind, UIMediaPreferences, canvas_position_from_window,
    hit_test_canvas_at, hit_test_canvas_from_window,
};
#[cfg(any(test, feature = "test-support"))]
#[path = "tests/test_support/mod.rs"]
pub mod test_support;

pub mod script;

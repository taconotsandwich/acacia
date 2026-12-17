#![forbid(unsafe_code)]

pub mod inspection;
mod node_descriptors;
pub mod plugin;
mod scene_assets;
pub use node_descriptors::{register_text_renderer_descriptor, register_ui_canvas_descriptor};

pub use acacia_ui_api::UI_ABI_MAX_MESSAGE_BYTES;
pub use acacia_ui_api::input_port::{UIInputDeviceKind, UIInputPromptInfo, UITextInputPurpose};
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
    CascadingStyleSheets, CompiledBindingKind, CompiledUIDocument, CompiledUIDocumentLoader, CssLoader, DomNode,
    DomNodeKind, DomTree, PseudoState,
};
pub use acacia_ui_core::{css_loader, dom};
pub use acacia_ui_mount::action_events::{
    UI_ACTION_FRAME_ARENA_BYTES, UI_RETAINED_ACTION_FRAMES, UIActionQueueExt, UIActionRecord, UIActionSink,
    UIActionSource,
};
pub use acacia_ui_mount::audio_cue::ui_audio_cue_system;
pub use acacia_ui_mount::canvas::{
    CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UICanvasMount, UICanvasMountRefusal,
    register_canvas_components, set_canvas_mount,
};
pub use acacia_ui_mount::canvas_state::{UIDebugHighlight, UIDocumentAssets};
pub use acacia_ui_mount::element_image::{
    UIElementImage, UIElementImageRefusal, UIElementImages, set_element_image, ui_element_image_pump,
    ui_element_image_system,
};
pub use acacia_ui_mount::extension::{
    UIExtensionAttachments, UIExtensionElement, UIExtensionElements, UIExtensionFrame, UIExtensionRefusal,
    UIMountedExtension, UIMountedExtensions, ui_extension_system,
};
pub use acacia_ui_mount::mounted::{
    MountedDom, MountedNode, MountedSelection, MountedUIInstance, UICollectionChange, UICollectionRecord,
    UIDocumentStore, UIHandleRefusal, UISelectionKey,
};
pub use acacia_ui_mount::packages::{UIPackageDescriptor, UIPackageRefusal, UIPackageRegistry};
pub use acacia_ui_mount::popup::{
    OpenPopup, PlacedPopup, TooltipHover, UIPopupAnchor, UIPopupBehavior, UIPopupLayer, UIPopupTag, place_popup,
};
pub use acacia_ui_mount::presentation::{
    DRAW_ELEMENT, UIBindingValue, UIBindingWrite, UIDrawItem, action_id_for_node, apply_presentation_bindings,
    apply_presentation_collection_diff, clear_presentation_focus, move_presentation_focus, presentation_binding,
    presentation_checked, presentation_collection, presentation_draw_list, presentation_element_rect,
    presentation_enabled, presentation_focus_within, presentation_hit_test_window, presentation_number,
    presentation_selected_index, presentation_selected_key, presentation_selected_keys, presentation_state,
    presentation_text, presentation_text_selection, presentation_tree_expanded, presentation_visible,
    replace_presentation_collection, replace_presentation_draw_list, set_presentation_binding,
    set_presentation_checked, set_presentation_class, set_presentation_enabled, set_presentation_number,
    set_presentation_selected_index, set_presentation_selected_key, set_presentation_selected_keys,
    set_presentation_state, set_presentation_text, set_presentation_text_ranges, set_presentation_text_selection,
    set_presentation_tree_expanded, set_presentation_visible, try_presentation_close_popup,
    try_presentation_collection_focus, try_presentation_focus, try_presentation_open_modal,
    try_presentation_open_popup, try_presentation_replace_selection, try_presentation_scroll_into_view,
};
pub use acacia_ui_mount::screen_flow::{
    UIKeyboardInsets, UISavedScreenFocus, UIScreenDescriptor, UIScreenEntry, UIScreenStack,
};
pub use acacia_ui_mount::semantics::{
    UISemanticActions, UISemanticNode, UISemanticRole, UISemanticState, UISemanticTree, UISemanticValue,
};
pub use acacia_ui_style::{
    AudioCue, AudioCueSlot, AudioCues, ColorScheme, HoverKind, MediaEnvironment, PointerPrecision, custom_state_id,
    custom_state_name, intern_custom_state,
};
pub use plugin::UIPlugin;
pub use {
    acacia_ui_input::UIOnScreenKeyboard, acacia_ui_input::UIPointerCapture,
    acacia_ui_mount::systems::focus::UIFocusModality, acacia_ui_mount::systems::focus::UIFocusScopeFrame,
    acacia_ui_mount::systems::focus::UIFocusScopeKind, acacia_ui_mount::systems::hit_test::canvas_position_from_window,
    acacia_ui_mount::systems::hit_test::hit_test_canvas_at,
    acacia_ui_mount::systems::hit_test::hit_test_canvas_from_window,
    acacia_ui_mount::systems::style::UIMediaPreferences,
};

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

pub use acacia_ui_mount::TextRenderer;
pub use acacia_ui_script::execute_presentation_message;

#[cfg(test)]
#[path = "tests/lib/frame/mod.rs"]
mod frame_tests;

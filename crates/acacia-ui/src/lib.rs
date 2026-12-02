#![forbid(unsafe_code)]

pub mod inspection;
mod node_descriptors;
pub mod plugin;
mod scene_assets;
pub use node_descriptors::{register_text_renderer_descriptor, register_ui_canvas_descriptor};

pub use acacia_ui_api::UI_ABI_MAX_MESSAGE_BYTES;
pub use acacia_ui_api::input_port::{UiInputDeviceKind, UiInputPromptInfo, UiTextInputPurpose};
pub use acacia_ui_api::{
    AbiType, UiActionBatch, UiActionCommand, UiActionCursor, UiActionCursorOverrun, UiActionEvent, UiActionId,
    UiActionModifiers, UiActionMount, UiActionPayload, UiActionPayloadData, UiActionReadError, UiActionReadErrorData,
    UiActionScroll, UiBindingId, UiCollectionFieldId, UiCollectionId, UiCommandError, UiDrawKind, UiElementId,
    UiElementRect, UiEventId, UiEventKey, UiEventPhase, UiFillRule, UiFocusDirection, UiHitTestResult, UiKeywordId,
    UiMessage, UiOptionElementId, UiOptionValue, UiPointerButton, UiPointerButtons, UiPointerFacts, UiPointerId,
    UiPointerType, UiPropertyId, UiPropertyValue, UiPropertyValueData, UiPropertyValueKind, UiScrollAlignment,
    UiSelectionMode, UiStateId, UiUnitScalar, UiValue, UiValueData,
};
pub use acacia_ui_core::{
    CascadingStyleSheets, CompiledBindingKind, CompiledUiDocument, CompiledUiDocumentLoader, CssLoader, DomNode,
    DomNodeKind, DomTree, PseudoState,
};
pub use acacia_ui_core::{css_loader, dom};
pub use acacia_ui_mount::action_events::{
    UI_ACTION_FRAME_ARENA_BYTES, UI_RETAINED_ACTION_FRAMES, UiActionQueueExt, UiActionRecord, UiActionSink,
    UiActionSource,
};
pub use acacia_ui_mount::audio_cue::{UiAudioCuePlayer, UiAudioCuePort, UiAudioCueRequest, ui_audio_cue_system};
pub use acacia_ui_mount::canvas::{
    CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UICanvas, UICanvasMount, UiCanvasMountRefusal,
    register_canvas_components, set_canvas_mount,
};
pub use acacia_ui_mount::canvas_state::{UiDebugHighlight, UiDocumentAssets};
pub use acacia_ui_mount::element_image::{
    UiElementImage, UiElementImageRefusal, UiElementImages, set_element_image, ui_element_image_pump,
    ui_element_image_system,
};
pub use acacia_ui_mount::extension::{
    UiExtensionAttachments, UiExtensionElement, UiExtensionElements, UiExtensionFrame, UiExtensionRefusal,
    UiMountedExtension, UiMountedExtensions, ui_extension_system,
};
pub use acacia_ui_mount::mounted::{
    MountedDom, MountedNode, MountedSelection, MountedUiInstance, UiCollectionChange, UiCollectionRecord,
    UiDocumentStore, UiHandleRefusal, UiSelectionKey, UiStyleReservation, UiStyleSnapshot,
};
pub use acacia_ui_mount::packages::{UiPackageDescriptor, UiPackageRefusal, UiPackageRegistry};
pub use acacia_ui_mount::popup::{
    OpenPopup, PlacedPopup, TooltipHover, UiPopupAnchor, UiPopupBehavior, UiPopupLayer, UiPopupTag, place_popup,
};
pub use acacia_ui_mount::presentation::{
    DRAW_ELEMENT, UiBindingValue, UiBindingWrite, UiDrawItem, action_id_for_node, apply_presentation_bindings,
    apply_presentation_collection_diff, clear_presentation_focus, clear_presentation_style, move_presentation_focus,
    presentation_binding, presentation_checked, presentation_collection, presentation_draw_list,
    presentation_element_rect, presentation_enabled, presentation_focus_within, presentation_hit_test,
    presentation_number, presentation_selected_index, presentation_selected_key, presentation_selected_keys,
    presentation_state, presentation_text, presentation_text_selection, presentation_tree_expanded,
    presentation_visible, replace_presentation_collection, replace_presentation_draw_list, set_presentation_binding,
    set_presentation_checked, set_presentation_class, set_presentation_enabled, set_presentation_number,
    set_presentation_selected_index, set_presentation_selected_key, set_presentation_selected_keys,
    set_presentation_state, set_presentation_style, set_presentation_text, set_presentation_text_ranges,
    set_presentation_text_selection, set_presentation_tree_expanded, set_presentation_visible,
    try_presentation_close_popup, try_presentation_collection_focus, try_presentation_focus,
    try_presentation_open_popup, try_presentation_replace_selection, try_presentation_scroll_into_view,
};
pub use acacia_ui_mount::screen_flow::{
    UiKeyboardInsets, UiSavedScreenFocus, UiScreenDescriptor, UiScreenEntry, UiScreenStack,
};
pub use acacia_ui_mount::semantics::{
    UiSemanticActions, UiSemanticNode, UiSemanticRole, UiSemanticState, UiSemanticTree, UiSemanticValue,
};
pub use acacia_ui_style::{
    AudioCue, AudioCueSlot, AudioCueSource, AudioCues, ColorScheme, HoverKind, MediaEnvironment, PointerPrecision,
    custom_state_id, custom_state_name, intern_custom_state, keyword_identity, longhand_id,
};
pub use plugin::UiPlugin;
pub use {
    acacia_ui_input::UiOnScreenKeyboard, acacia_ui_input::UiPointerCapture,
    acacia_ui_mount::systems::focus::UiFocusModality, acacia_ui_mount::systems::focus::UiFocusScopeFrame,
    acacia_ui_mount::systems::focus::UiFocusScopeKind, acacia_ui_mount::systems::hit_test::canvas_position_from_window,
    acacia_ui_mount::systems::hit_test::hit_test_canvas_at,
    acacia_ui_mount::systems::hit_test::hit_test_canvas_from_window,
    acacia_ui_mount::systems::style::UiMediaPreferences,
};

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

pub use acacia_ui_mount::TextRenderer;
pub use acacia_ui_script::execute_presentation_message;

#[cfg(test)]
#[path = "tests/lib/frame/mod.rs"]
mod frame_tests;
